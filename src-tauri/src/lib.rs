use rusqlite::{params, Connection, Result};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fs;
use tauri::Manager;

#[derive(Serialize, Deserialize)]
struct OllamaResponse {
    response: String,
    done: bool,
}

#[tauri::command]
async fn ask_ollama(prompt: String) -> Result<String, String> {
    let client = reqwest::Client::new();
    let res = client
        .post("http://localhost:11434/api/generate")
        .json(&json!({
            "model": "llama3.2", // Make sure this matches the model you pulled!
            "prompt": prompt,
            "stream": false      // We will switch to streaming later for the "typing" effect
        }))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if res.status().is_success() {
        let ollama_res: OllamaResponse = res.json().await.map_err(|e| e.to_string())?;
        Ok(ollama_res.response)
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
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
