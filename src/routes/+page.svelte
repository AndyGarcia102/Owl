<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { invoke } from "@tauri-apps/api/core";
  import { marked } from "marked";
  import { tick, onMount } from "svelte";

  // --- INTERFACES ---
  // Matches Rust `ChatEntry`
  interface Chat {
    id: number;
    title: string;
    timestamp: string;
  }

  // Matches Rust `MessageEntry`
  interface Message {
    role: "user" | "assistant";
    content: string;
  }

  // --- CONFIGURATION ---
  // Configure Marked for code highlighting and copy buttons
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
  // UI Flags
  let isThinking = $state(false);
  let activeMenu = $state<string | number | null>(null);

  // History
  let showHistory = $state(true);
  let showFiles = $state(true);

  // Data
  let message = $state("");
  let messages = $state<Message[]>([]);
  let chats = $state<Chat[]>([]);
  let files = $state<any[]>([]);
  let currentChatId = $state<number | null>(null);

  // DOM References
  let textareaRef: HTMLTextAreaElement;
  let chatContainer: HTMLDivElement;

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
    try {
      // Fetch messages from Rust
      // Note: We use 'chat_id' to match the Rust function argument name exactly
      const history = await invoke<Message[]>("get_messages", { chatId: id });

      messages = history;
      await scrollToBottom();
    } catch (err) {
      console.error("Failed to load message history:", err);
    }
  }

  // --- UI ACTIONS ---

  // Resets the UI for a fresh conversation.
  // We do NOT create a DB entry yet; that happens on the first message.
  function startNewChat() {
    currentChatId = null;
    messages = [];
    activeMenu = null;
    if (textareaRef) textareaRef.focus();
  }

  async function sendMessage() {
    if (!message.trim()) return;

    const userText = message;
    message = ""; // Clear input immediately
    if (textareaRef) textareaRef.style.height = "auto"; // Reset height

    // 1. Setup Chat ID (Create if new)
    if (currentChatId === null) {
      try {
        const title =
          userText.slice(0, 30) + (userText.length > 30 ? "..." : "");
        currentChatId = await invoke<number>("save_chat", { title });
        await loadChatList(); // Refresh sidebar to show the new chat
      } catch (err) {
        console.error("Failed to create new chat:", err);
        return; // Stop if we can't save
      }
    }

    // 2. Optimistic UI Update (Show user message immediately)
    const userMsg: Message = { role: "user", content: userText };
    messages = [...messages, userMsg];
    await scrollToBottom();

    // 3. Save User Message to DB
    await invoke("save_message", {
      chatId: currentChatId,
      role: "user",
      content: userText,
    });

    // 4. Trigger AI
    isThinking = true;

    try {
      const response = await invoke<string>("ask_ollama", { prompt: userText });

      // 5. Update UI with AI Response
      const aiMsg: Message = { role: "assistant", content: response };
      messages = [...messages, aiMsg];

      // 6. Save AI Message to DB
      await invoke("save_message", {
        chatId: currentChatId,
        role: "assistant",
        content: response,
      });

      await scrollToBottom();
    } catch (e) {
      console.error(e);
      messages = [...messages, { role: "assistant", content: "Error: " + e }];
    } finally {
      isThinking = false;
    }
  }

  async function handleUpload() {
    try {
      const selected = await open({
        multiple: false,
        filters: [{ name: "Documents", extensions: ["pdf", "txt", "docx"] }],
      });
      if (selected) {
        files.push({ name: "New_Upload.pdf", status: "ready" });
      }
    } catch (err) {
      console.error(err);
    }
  }

  async function deleteChat(id: number) {
    try {
      // 1. Tell Rust to delete it from the DB
      await invoke("delete_chat", { chatId: id });

      // 2. Remove it from the UI immediately
      chats = chats.filter((c) => c.id !== id);

      // 3. If we deleted the active chat, reset to "New Chat" mode
      if (currentChatId === id) {
        startNewChat();
      }
    } catch (err) {
      console.error("Failed to delete chat:", err);
    } finally {
      activeMenu = null;
    }
  }

  async function renameChat(id: number, currentTitle: string) {
    activeMenu = null; // Close the menu immediately

    // Simple browser prompt for the new name
    const newTitle = prompt("Rename chat:", currentTitle);

    // If user cancelled or entered empty string, do nothing
    if (!newTitle || !newTitle.trim()) return;

    try {
      await invoke("rename_chat", { chatId: id, newTitle: newTitle });

      // Update the UI immediately without reloading from DB
      chats = chats.map((chat) =>
        chat.id === id ? { ...chat, title: newTitle } : chat,
      );
    } catch (err) {
      console.error("Failed to rename chat:", err);
    }
  }

  // --- HELPERS ---

  async function scrollToBottom() {
    await tick(); // Wait for DOM update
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
        <button
          onclick={(e) => {
            e.stopPropagation();
            showHistory = !showHistory;
          }}
          class="flex items-center justify-between w-full text-[11px] font-bold text-zinc-500 uppercase tracking-widest mb-2 hover:text-zinc-300 transition"
        >
          <span>Recent Chats</span>
          <span class="transform transition {showHistory ? 'rotate-90' : ''}"
            >›</span
          >
        </button>

        {#if showHistory}
          <div class="space-y-1">
            {#each chats as chat}
              <div
                class="group relative flex items-center justify-between px-3 py-2 rounded-md transition cursor-pointer
                {currentChatId === chat.id
                  ? 'bg-zinc-800 text-white'
                  : 'hover:bg-zinc-800/50 text-zinc-400'}"
              >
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
                        renameChat(chat.id, chat.title);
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
              </div>
            {/each}
          </div>
        {/if}
      </div>

      <div>
        <button
          onclick={(e) => {
            e.stopPropagation();
            showFiles = !showFiles;
          }}
          class="flex items-center justify-between w-full text-[11px] font-bold text-zinc-500 uppercase tracking-widest mb-2 hover:text-zinc-300 transition"
        >
          <span>Knowledge Base</span>
          <span class="transform transition {showFiles ? 'rotate-90' : ''}"
            >›</span
          >
        </button>
        {#if showFiles}
          <div class="space-y-2">
            {#each files as file}
              <div
                class="group relative flex items-center justify-between px-3 py-2 bg-zinc-900/40 rounded-md border border-zinc-800/50 hover:border-zinc-700 transition"
              >
                <div class="flex items-center gap-2 overflow-hidden">
                  <div
                    class="w-2 h-2 rounded-full flex-shrink-0 {file.status ===
                    'indexed'
                      ? 'bg-emerald-500'
                      : 'bg-amber-500'}"
                  ></div>
                  <span class="truncate text-zinc-300 text-xs">{file.name}</span
                  >
                </div>
              </div>
            {/each}
            <button
              onclick={(e) => {
                e.stopPropagation();
                handleUpload();
              }}
              class="w-full mt-2 py-2 border border-dashed border-zinc-700 text-zinc-500 hover:text-zinc-300 hover:border-zinc-500 rounded-md text-xs transition flex items-center justify-center gap-2"
            >
              <span>+ Add Document</span>
            </button>
          </div>
        {/if}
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
    </div>

    <div class="p-8 pt-0" onclick={closeMenu}>
      <div class="max-w-4xl mx-auto relative group">
        <div
          class="relative flex bg-zinc-900 border border-zinc-800 rounded-2xl focus-within:border-zinc-600 transition shadow-2xl items-end"
        >
          <textarea
            bind:this={textareaRef}
            bind:value={message}
            oninput={adjustHeight}
            onkeydown={handleKeydown}
            placeholder="Ask anything..."
            rows="1"
            class="flex-1 bg-transparent border-none py-4 px-6 focus:ring-0 outline-none text-base text-zinc-200 placeholder:text-zinc-600 resize-none max-h-48 overflow-y-auto"
          ></textarea>

          <div class="pb-3 pr-3">
            <button
              onclick={sendMessage}
              disabled={!message.trim() || isThinking}
              class="bg-white text-black h-8 w-8 rounded-lg font-bold hover:bg-zinc-200 disabled:opacity-30 disabled:hover:bg-white transition flex items-center justify-center"
            >
              ↑
            </button>
          </div>
        </div>
      </div>
    </div>
  </main>
</div>
