<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { invoke } from "@tauri-apps/api/core";
  import { marked } from "marked";
  import { tick, onMount } from "svelte";

  // --- INTERFACES ---
  interface Chat {
    id: number;
    title: string;
    timestamp: string;
  }

  interface Message {
    role: "user" | "assistant";
    content: string;
  }

  // --- CONFIGURATION ---
  const renderer = new marked.Renderer();
  renderer.code = ({ text, lang }) => {
    const id = Math.random().toString(36).slice(2, 11);
    return `
      <div class="relative group my-4">
        <div class="absolute right-2 top-2 opacity-0 group-hover:opacity-100 transition">
            <button onclick="navigator.clipboard.writeText(this.parentElement.nextElementSibling.innerText); this.innerText='Copied!'; setTimeout(()=>this.innerText='Copy', 2000)" 
                    class="bg-zinc-700 hover:bg-zinc-600 text-xs text-white px-2 py-1 rounded shadow-md border border-zinc-600">
              Copy
            </button>
        </div>
        <pre class="bg-black/30 p-4 rounded-lg overflow-x-auto border border-zinc-800"><code id="${id}" class="language-${lang || "text"} text-sm font-mono">${text}</code></pre>
      </div>
    `;
  };
  marked.setOptions({ renderer });

  // --- STATE MANAGEMENT ---
  let isThinking = $state(false);
  let activeMenu = $state<number | null>(null);

  // Data
  let message = $state("");
  let messages = $state<Message[]>([]);
  let chats = $state<Chat[]>([]);
  let files = $state<any[]>([]);
  let currentChatId = $state<number | null>(null);

  // Renaming State (THIS WAS MISSING)
  let editingChatId = $state<number | null>(null);
  let editingTitle = $state("");

  // DOM References
  let textareaRef: HTMLTextAreaElement;
  let chatContainer: HTMLDivElement;
  let editInputRef: HTMLInputElement;

  // --- LIFECYCLE ---
  onMount(async () => {
    await loadChatList();
  });

  // --- BACKEND INTERACTIONS ---
  async function loadChatList() {
    try {
      chats = await invoke("get_chats");
    } catch (err) {
      console.error("Failed to load chats:", err);
    }
  }

  async function loadChat(id: number) {
    currentChatId = id;
    files = []; // <--- NEW: Clear pending files when switching chats
    try {
      const history = await invoke<Message[]>("get_messages", { chatId: id });
      messages = history;
      await scrollToBottom();
    } catch (err) {
      console.error("Failed to load message history:", err);
    }
  }

  async function deleteChat(id: number) {
    try {
      await invoke("delete_chat", { chatId: id });
      chats = chats.filter((c) => c.id !== id);
      if (currentChatId === id) startNewChat();
    } catch (err) {
      console.error("Failed to delete chat:", err);
    } finally {
      activeMenu = null;
    }
  }

  // --- RENAMING LOGIC ---
  async function startRename(chatId: number, currentTitle: string) {
    activeMenu = null;
    editingChatId = chatId;
    editingTitle = currentTitle;
    await tick();
    if (editInputRef) editInputRef.focus();
  }

  async function submitRename() {
    if (editingChatId === null) return;
    if (!editingTitle.trim()) {
      cancelRename();
      return;
    }

    try {
      await invoke("rename_chat", {
        chatId: editingChatId,
        newTitle: editingTitle,
      });
      chats = chats.map((c) =>
        c.id === editingChatId ? { ...c, title: editingTitle } : c,
      );
    } catch (err) {
      console.error("Failed to rename:", err);
    } finally {
      editingChatId = null;
    }
  }

  function cancelRename() {
    editingChatId = null;
    editingTitle = "";
  }

  function handleRenameKeydown(e: KeyboardEvent) {
    if (e.key === "Enter") submitRename();
    if (e.key === "Escape") cancelRename();
  }

  // --- UI ACTIONS ---
  function startNewChat() {
    currentChatId = null;
    messages = [];
    files = []; // <--- NEW: Clear pending files when starting fresh
    activeMenu = null;
    if (textareaRef) textareaRef.focus();
  }

  async function sendMessage() {
    // Allow sending if there is text OR a file
    if (!message.trim() && files.length === 0) return;

    const userText = message;
    message = "";
    if (textareaRef) textareaRef.style.height = "auto";

    // 1. Setup Chat ID (Create if new)
    if (currentChatId === null) {
      try {
        const title = userText.slice(0, 30) || "New Chat";
        currentChatId = await invoke<number>("save_chat", { title });
        await loadChatList();
      } catch (err) {
        console.error("Failed to create new chat:", err);
        return;
      }
    }

    // 2. Prepare the Payload (Text + File)
    let finalPrompt = userText;
    let uiDisplayContent = userText; // What we show in the chat bubble

    // --- NEW: Handle File Reading ---
    if (files.length > 0) {
      const file = files[0]; // Currently handling just 1 file
      try {
        // Read the file from disk using our new Rust command
        const fileContent = await invoke<string>("read_file_content", {
          path: file.path,
        });

        // Construct the "Context Injection" Prompt
        finalPrompt = `I have uploaded a file named "${file.name}". Here is the content:\n\n${fileContent}\n\n---\n\nUser Question: ${userText}`;

        // Optional: Update UI to show we sent a file
        uiDisplayContent = `[File: ${file.name}]\n${userText}`;
      } catch (err) {
        console.error("Failed to read file:", err);
        messages = [
          ...messages,
          { role: "assistant", content: "⚠️ Error reading file: " + err },
        ];
        return;
      }
    }

    // 3. Optimistic UI Update
    messages = [...messages, { role: "user", content: uiDisplayContent }];
    await scrollToBottom();

    // 4. Save User Message (We save the "Display" content to DB, or 'finalPrompt' if you want the full context saved)
    await invoke("save_message", {
      chatId: currentChatId,
      role: "user",
      content: uiDisplayContent,
    });

    // 5. Clear Files (They are sent now)
    files = [];

    // 6. Trigger AI
    isThinking = true;
    // ... inside sendMessage ...

    // 5. Trigger AI
    isThinking = true;
    try {
      console.log("Sending Request to Ollama for Chat ID:", currentChatId); // Debug Log

      if (currentChatId === null) throw new Error("Chat ID is null!");

      // FIX: Send BOTH formats to ensure the backend finds the one it wants
      const response = await invoke<string>("ask_ollama", {
        chatId: currentChatId,
        chat_id: currentChatId,
      });

      const aiMsg: Message = { role: "assistant", content: response };
      messages = [...messages, aiMsg];

      await invoke("save_message", {
        chatId: currentChatId,
        role: "assistant",
        content: response,
      });

      await scrollToBottom();
    } catch (e) {
      console.error("Ollama Error:", e); // Check this in console if it fails
      messages = [...messages, { role: "assistant", content: "Error: " + e }];
    } finally {
      isThinking = false;
    }
  }

  async function handleUpload() {
    try {
      const selected = await open({
        multiple: false, // Set to true if you want multiple
        directory: false,
        filters: [
          {
            name: "Documents",
            extensions: ["pdf", "txt", "md", "rs", "js", "docx"],
          },
        ],
      });

      if (selected) {
        // 'selected' is a string path (or array of paths if multiple: true)
        const path = selected as string;
        const name = path.split(/[\\/]/).pop() || "File"; // Extract filename from path

        files = [...files, { name, path, status: "ready" }];
      }
    } catch (err) {
      console.error(err);
    }
  }

  // --- HELPERS ---
  async function scrollToBottom() {
    await tick();
    if (chatContainer) {
      chatContainer.scrollTo({
        top: chatContainer.scrollHeight,
        behavior: "smooth",
      });
    }
  }

  function adjustHeight() {
    if (textareaRef) {
      textareaRef.style.height = "auto";
      textareaRef.style.height = textareaRef.scrollHeight + "px";
    }
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      sendMessage();
    }
  }

  function closeMenu() {
    activeMenu = null;
  }
</script>

<div
  class="flex h-screen w-screen overflow-hidden font-sans text-sm"
  onclick={closeMenu}
>
  <aside
    class="glass w-[var(--sidebar-width)] flex flex-col h-full flex-shrink-0 z-20"
  >
    <div class="p-4 pt-6">
      <div class="flex items-center gap-2 mb-6 px-2">
        <div
          class="w-8 h-8 bg-blue-600 rounded-lg flex items-center justify-center font-bold text-white shadow-lg shadow-blue-500/20"
        >
          O
        </div>
        <h1 class="text-xl font-bold tracking-tight">Owl</h1>
      </div>

      <button
        onclick={startNewChat}
        class="w-full flex items-center gap-3 px-3 py-2 bg-zinc-800 hover:bg-zinc-700 text-zinc-200 rounded-lg transition border border-zinc-700/50 mb-2"
      >
        <span class="text-lg">+</span> <span>New Chat</span>
      </button>
    </div>

    <div class="flex-1 overflow-y-auto px-4 space-y-6 pb-4">
      <div>
        <div
          class="flex items-center justify-between w-full text-[11px] font-bold text-zinc-500 uppercase tracking-widest mb-2 px-2"
        >
          <span>Recent Chats</span>
        </div>

        <div class="space-y-1">
          {#each chats as chat}
            <div
              class="group relative flex items-center justify-between px-3 py-2 rounded-md transition
              {currentChatId === chat.id
                ? 'bg-zinc-800 text-white'
                : 'hover:bg-zinc-800/50 text-zinc-400'}"
            >
              {#if editingChatId === chat.id}
                <input
                  bind:this={editInputRef}
                  bind:value={editingTitle}
                  onkeydown={handleRenameKeydown}
                  onblur={submitRename}
                  class="flex-1 bg-zinc-900 text-white text-xs px-2 py-1 rounded border border-blue-500 outline-none"
                />
              {:else}
                <button
                  onclick={() => loadChat(chat.id)}
                  class="text-left truncate hover:text-zinc-200 text-xs flex-1"
                >
                  {chat.title}
                </button>

                <button
                  onclick={(e) => {
                    e.stopPropagation();
                    activeMenu = activeMenu === chat.id ? null : chat.id;
                  }}
                  class="opacity-0 group-hover:opacity-100 p-1 hover:bg-zinc-700 rounded text-zinc-400 hover:text-white transition"
                  >⋮</button
                >

                {#if activeMenu === chat.id}
                  <div
                    class="absolute right-0 top-8 z-50 w-32 bg-zinc-900 border border-zinc-700 rounded-lg shadow-xl overflow-hidden animate-in fade-in zoom-in-95 duration-100"
                  >
                    <button
                      onclick={(e) => {
                        e.stopPropagation();
                        startRename(chat.id, chat.title);
                      }}
                      class="w-full text-left px-4 py-2 text-xs text-zinc-300 hover:bg-zinc-800 transition border-b border-zinc-800"
                      >✎ Rename</button
                    >

                    <button
                      onclick={(e) => {
                        e.stopPropagation();
                        deleteChat(chat.id);
                      }}
                      class="w-full text-left px-4 py-2 text-xs text-red-400 hover:bg-red-500/10 transition"
                      >🗑 Delete</button
                    >
                  </div>
                {/if}
              {/if}
            </div>
          {/each}
        </div>
      </div>
    </div>
  </aside>

  <main class="flex-1 flex flex-col relative bg-[#09090b]">
    <div
      bind:this={chatContainer}
      class="flex-1 overflow-y-auto p-8 space-y-8 scroll-smooth"
      onclick={closeMenu}
    >
      {#each messages as msg}
        <div
          class="flex {msg.role === 'user'
            ? 'justify-end'
            : 'justify-start'} animate-in fade-in slide-in-from-bottom-2 duration-300"
        >
          <div
            class="max-w-[85%] px-5 py-3.5 rounded-2xl leading-relaxed
            {msg.role === 'user'
              ? 'bg-blue-600 text-white'
              : 'bg-zinc-900 border border-zinc-800 text-zinc-300'}"
          >
            {#if msg.role === "user"}
              <p class="whitespace-pre-wrap">{msg.content}</p>
            {:else}
              <div class="prose prose-invert prose-sm max-w-none">
                {@html marked(msg.content)}
              </div>
            {/if}
          </div>
        </div>
      {/each}

      {#if isThinking}
        <div class="flex justify-start opacity-50">
          <span class="bg-zinc-900 px-4 py-2 rounded-lg text-xs"
            >Owl is thinking...</span
          >
        </div>
      {/if}

      <div class="h-24"></div>
    </div>

    <div class="p-6 pb-8" onclick={closeMenu}>
      <div class="max-w-4xl mx-auto">
        <div
          class="bg-zinc-900 border border-zinc-800 rounded-3xl focus-within:border-zinc-600 focus-within:bg-zinc-900/80 transition shadow-2xl flex flex-col"
        >
          <textarea
            bind:this={textareaRef}
            bind:value={message}
            oninput={adjustHeight}
            onkeydown={handleKeydown}
            placeholder="Ask anything..."
            rows="1"
            class="w-full bg-transparent border-none pt-4 px-5 focus:ring-0 outline-none text-base text-zinc-200 placeholder:text-zinc-500 resize-none max-h-64 overflow-y-auto"
          ></textarea>

          <div class="flex justify-between items-center px-3 pb-3 pt-2">
            <button
              onclick={handleUpload}
              class="{files.length > 0
                ? 'px-4 w-auto'
                : 'w-10'} h-10 rounded-full hover:bg-zinc-800 text-zinc-400 hover:text-white transition flex items-center justify-center gap-2"
              title="Add files"
            >
              <svg
                xmlns="http://www.w3.org/2000/svg"
                width="20"
                height="20"
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                stroke-width="2"
                stroke-linecap="round"
                stroke-linejoin="round"
              >
                <path d="M5 12h14" /><path d="M12 5v14" />
              </svg>

              {#if files.length > 0}
                <span
                  class="text-xs bg-blue-600 text-white px-2 py-0.5 rounded-full font-bold"
                  >{files.length}</span
                >
              {/if}
            </button>

            <button
              onclick={sendMessage}
              disabled={!message.trim() || isThinking}
              class="p-2 bg-white text-black rounded-full hover:bg-zinc-200 disabled:opacity-30 disabled:hover:bg-white transition"
            >
              <svg
                xmlns="http://www.w3.org/2000/svg"
                width="15"
                height="15"
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                stroke-width="2"
                stroke-linecap="round"
                stroke-linejoin="round"
                class="lucide lucide-arrow-up"
                ><path d="m5 12 7-7 7 7" /><path d="M12 19V5" /></svg
              >
            </button>
          </div>
        </div>

        <div class="text-center mt-3">
          <p class="text-[10px] text-zinc-600">
            Owl can make mistakes. Check important info.
          </p>
        </div>
      </div>
    </div>
  </main>
</div>
