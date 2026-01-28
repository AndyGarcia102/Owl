use regex::Regex;
use rusqlite::{params, Connection, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::fs::File;
use std::io::Read;
use tauri::Manager;

#[derive(Serialize, Deserialize)]
struct OllamaResponse {
    response: String,
    done: bool,
}

#[derive(Serialize, Deserialize)]
struct OllamaMessage {
    role: String,
    content: String,
}

#[derive(Serialize)]
struct ChatRequest {
    model: String,
    messages: Vec<OllamaMessage>,
    stream: bool,
}

#[derive(Deserialize)]
struct OllamaChatResponse {
    message: OllamaMessage,
    done: bool,
}

#[tauri::command]
async fn ask_ollama(
    chat_id: i64,
    prompt: Option<String>, // <--- THIS IS CRITICAL
    app_handle: tauri::AppHandle,
) -> Result<String, String> {
    // 1. Read history from DB
    let mut history = {
        let app_dir = app_handle
            .path()
            .app_data_dir()
            .map_err(|e| e.to_string())?;
        let db_path = app_dir.join("owl_database.db");
        let conn = Connection::open(db_path).map_err(|e| e.to_string())?;

        let mut stmt = conn
            .prepare("SELECT role, content FROM messages WHERE chat_id = ? ORDER BY timestamp ASC")
            .map_err(|e| e.to_string())?;

        let message_iter = stmt
            .query_map(params![chat_id], |row| {
                Ok(OllamaMessage {
                    role: row.get(0)?,
                    content: row.get(1)?,
                })
            })
            .map_err(|e| e.to_string())?;

        let mut msgs = Vec::new();
        for msg in message_iter {
            msgs.push(msg.map_err(|e| e.to_string())?);
        }
        msgs
    };

    // 2. INJECT THE FILE CONTENT
    // If the frontend sent a 'prompt' (which includes the file), we use that
    // instead of the simple text found in the database.
    if let Some(actual_prompt) = prompt {
        if let Some(last_msg) = history.last_mut() {
            // Overwrite the last message (which is currently just "[File: ...]")
            // with the full content including the <file_content> tags.
            last_msg.content = actual_prompt;
        } else {
            // Fallback: If history was empty for some reason, add the prompt as a new message
            history.push(OllamaMessage {
                role: "user".to_string(),
                content: actual_prompt,
            });
        }
    }

    // 3. Send to Ollama
    let client = reqwest::Client::new();
    let res = client
        .post("http://localhost:11434/api/chat")
        .json(&ChatRequest {
            model: "llama3.2".to_string(),
            messages: history,
            stream: false,
        })
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if res.status().is_success() {
        let ollama_res: OllamaChatResponse = res.json().await.map_err(|e| e.to_string())?;
        Ok(ollama_res.message.content)
    } else {
        Err(format!("Ollama Error: {}", res.status()))
    }
}

fn init_db(app_handle: &tauri::AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    // Get the path where the app should store data
    let app_dir = app_handle.path().app_data_dir()?;
    if !app_dir.exists() {
        fs::create_dir_all(&app_dir)?;
    }
    let db_path = app_dir.join("owl_database.db");

    let conn = Connection::open(db_path)?;

    // Create a table for conversations
    conn.execute(
        "CREATE TABLE IF NOT EXISTS chats (
            id INTEGER PRIMARY KEY,
            title TEXT NOT NULL,
            timestamp DATETIME DEFAULT CURRENT_TIMESTAMP
        )",
        [],
    )?;

    // Create a table for documents
    conn.execute(
        "CREATE TABLE IF NOT EXISTS documents (
            id INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            path TEXT NOT NULL,
            status TEXT NOT NULL
        )",
        [],
    )?;

    // Update this part inside init_db in src-tauri/src/lib.rs
    conn.execute(
        "CREATE TABLE IF NOT EXISTS messages (
        id INTEGER PRIMARY KEY,
        chat_id INTEGER NOT NULL,
        role TEXT NOT NULL,
        content TEXT NOT NULL,
        timestamp DATETIME DEFAULT CURRENT_TIMESTAMP,
        FOREIGN KEY(chat_id) REFERENCES chats(id)
    )",
        [],
    )?;

    Ok(())
}

#[tauri::command]
fn save_chat(title: String, app_handle: tauri::AppHandle) -> Result<i64, String> {
    // <--- Change return type to i64
    let app_dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?;
    let db_path = app_dir.join("owl_database.db");
    let conn = rusqlite::Connection::open(db_path).map_err(|e| e.to_string())?;

    conn.execute(
        "INSERT INTO chats (title) VALUES (?)",
        rusqlite::params![title],
    )
    .map_err(|e| e.to_string())?;

    // RETURN THE NEW ID
    let id = conn.last_insert_rowid();
    Ok(id)
}

#[derive(Serialize, Deserialize)]
struct ChatEntry {
    id: i64,
    title: String,
    timestamp: String,
}

#[tauri::command]
fn get_chats(app_handle: tauri::AppHandle) -> Result<Vec<ChatEntry>, String> {
    let app_dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?;
    let db_path = app_dir.join("owl_database.db");

    let conn = Connection::open(db_path).map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare("SELECT id, title, timestamp FROM chats ORDER BY timestamp DESC")
        .map_err(|e| e.to_string())?;

    let chat_iter = stmt
        .query_map([], |row| {
            Ok(ChatEntry {
                id: row.get(0)?,
                title: row.get(1)?,
                timestamp: row.get(2)?,
            })
        })
        .map_err(|e| e.to_string())?;

    let mut chats = Vec::new();
    for chat in chat_iter {
        chats.push(chat.map_err(|e| e.to_string())?);
    }

    Ok(chats)
}

#[derive(Serialize, Deserialize, Clone)]
struct MessageEntry {
    role: String,
    content: String,
}

#[tauri::command]
fn save_message(
    chat_id: i64,
    role: String,
    content: String,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    let app_dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?;
    let db_path = app_dir.join("owl_database.db");
    let conn = Connection::open(db_path).map_err(|e| e.to_string())?;

    conn.execute(
        "INSERT INTO messages (chat_id, role, content) VALUES (?, ?, ?)",
        params![chat_id, role, content],
    )
    .map_err(|e| e.to_string())?;

    Ok(())
}

#[tauri::command]
fn get_messages(chat_id: i64, app_handle: tauri::AppHandle) -> Result<Vec<MessageEntry>, String> {
    let app_dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?;
    let db_path = app_dir.join("owl_database.db");
    let conn = Connection::open(db_path).map_err(|e| e.to_string())?;

    let mut stmt = conn
        .prepare("SELECT role, content FROM messages WHERE chat_id = ? ORDER BY timestamp ASC")
        .map_err(|e| e.to_string())?;

    let msg_iter = stmt
        .query_map([chat_id], |row| {
            Ok(MessageEntry {
                role: row.get(0)?,
                content: row.get(1)?,
            })
        })
        .map_err(|e| e.to_string())?;

    let mut messages = Vec::new();
    for msg in msg_iter {
        messages.push(msg.map_err(|e| e.to_string())?);
    }
    Ok(messages)
}

#[tauri::command]
fn delete_chat(chat_id: i64, app_handle: tauri::AppHandle) -> Result<(), String> {
    let app_dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?;
    let db_path = app_dir.join("owl_database.db");
    let conn = Connection::open(db_path).map_err(|e| e.to_string())?;

    // 1. Delete all messages in this chat first (cleanup)
    conn.execute("DELETE FROM messages WHERE chat_id = ?", params![chat_id])
        .map_err(|e| e.to_string())?;

    // 2. Delete the chat itself
    conn.execute("DELETE FROM chats WHERE id = ?", params![chat_id])
        .map_err(|e| e.to_string())?;

    Ok(())
}

#[tauri::command]
fn rename_chat(
    chat_id: i64,
    new_title: String,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    let app_dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?;
    let db_path = app_dir.join("owl_database.db");
    let conn = Connection::open(db_path).map_err(|e| e.to_string())?;

    conn.execute(
        "UPDATE chats SET title = ? WHERE id = ?",
        params![new_title, chat_id],
    )
    .map_err(|e| e.to_string())?;

    Ok(())
}

// --- HELPER: Extract text from DOCX (which is a Zip of XMLs) ---
// Replace the existing read_docx function
fn read_docx(path: &str) -> Result<String, String> {
    let file = File::open(path).map_err(|e| format!("Could not open file: {}", e))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("Could not unzip DOCX: {}", e))?;

    // Try to find the main document XML
    let mut document_xml = archive.by_name("word/document.xml").map_err(|_| {
        "Invalid DOCX: 'word/document.xml' not found. Is this a valid Word file?".to_string()
    })?;

    let mut xml_content = String::new();
    document_xml
        .read_to_string(&mut xml_content)
        .map_err(|e| e.to_string())?;

    // --- BETTER PARSING LOGIC ---
    // Instead of stripping all tags (which might delete text if formatting is weird),
    // we specifically look for the <w:t> tags which contain the actual text.
    let mut text_output = String::new();
    let re = Regex::new(r"<w:t[^>]*>([^<]*)</w:t>").map_err(|e| e.to_string())?;

    for cap in re.captures_iter(&xml_content) {
        if let Some(matched_text) = cap.get(1) {
            text_output.push_str(matched_text.as_str());
            text_output.push(' '); // Add space between words/segments
        }
    }

    if text_output.is_empty() {
        return Err("DOCX Parsed but found no text content.".to_string());
    }

    Ok(text_output)
}

// --- MAIN COMMAND ---
#[tauri::command]
fn read_file_content(path: String) -> Result<String, String> {
    let lower_path = path.to_lowercase();

    // 1. PDF Handling
    if lower_path.ends_with(".pdf") {
        match pdf_extract::extract_text(&path) {
            Ok(text) => Ok(text),
            Err(e) => Err(format!("PDF Error: {}", e)),
        }
    }
    // 2. DOCX Handling
    else if lower_path.ends_with(".docx") {
        read_docx(&path)
    }
    // 3. Fallback: Text / Code Files
    else {
        std::fs::read_to_string(&path).map_err(|e| format!("File Read Error: {}", e))
    }
}

#[tauri::command]
fn delete_all_chats(app_handle: tauri::AppHandle) -> Result<(), String> {
    let app_dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?;
    let db_path = app_dir.join("owl_database.db");
    let conn = Connection::open(db_path).map_err(|e| e.to_string())?;

    // Delete everything
    conn.execute("DELETE FROM messages", [])
        .map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM chats", [])
        .map_err(|e| e.to_string())?;

    // Optional: Vacuum to reclaim disk space
    conn.execute("VACUUM", []).map_err(|e| e.to_string())?;

    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            // Initialize the database on startup
            init_db(app.handle())?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            ask_ollama,
            save_chat,
            get_chats,
            save_message,
            get_messages,
            delete_chat,
            rename_chat,
            read_file_content,
            delete_all_chats,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
