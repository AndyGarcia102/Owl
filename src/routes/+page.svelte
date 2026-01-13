<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { invoke } from "@tauri-apps/api/core";
  import { marked } from "marked";
  import { tick } from "svelte";
  import { onMount } from "svelte";

  // --- CONFIGURATION ---
  const renderer = new marked.Renderer();
  renderer.code = ({ text, lang }) => {
    const id = Math.random().toString(36).substr(2, 9);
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

  // --- STATE ---
  let message = $state("");
  let isThinking = $state(false);
  let showHistory = $state(true);
  let showFiles = $state(true);
  let activeMenu = $state<string | number | null>(null);
  let chatHistory = $state([
    {
      role: "assistant",
      text: "Hello! I can read your documents. How can I help today?",
    },
  ]);
  let files = $state<any[]>([]); // Add this if you haven't already
  // Start with an empty list instead of mock data
  let recentChats = $state<any[]>([]);

  // Element References
  let textareaRef: HTMLTextAreaElement;
  let chatContainer: HTMLDivElement; // <--- NEW: Reference to the scroll box

  // Function to refresh chats from DB
  async function loadChats() {
    try {
      recentChats = await invoke("get_chats");
    } catch (err) {
      console.error("Failed to load chats:", err);
    }
  }

  // Run this the moment the app window appears
  onMount(() => {
    loadChats();
  });

  async function startNewChat() {
    const title = "New Conversation " + (recentChats.length + 1);
    try {
      // 1. CAPTURE the ID returned from Rust
      const newId = await invoke<number>("save_chat", { title });

      // 2. ASSIGN it to the state variable immediately
      currentChatId = newId;

      console.log("New chat created with ID:", currentChatId); // Debug check

      await loadChats();
      chatHistory = [{ role: "assistant", text: "How can I help you today?" }];

      // Return the ID so sendMessage knows it exists
      return newId;
    } catch (err) {
      console.error(err);
      return null;
    }
  }

  // --- ACTIONS ---

  // Helper: Scroll to bottom smoothly
  async function scrollToBottom() {
    await tick(); // Wait for the new message to actually render in the HTML
    if (chatContainer) {
      chatContainer.scrollTo({
        top: chatContainer.scrollHeight,
        behavior: "smooth",
      });
    }
  }

  function closeMenu() {
    activeMenu = null;
  }

  function deleteChat(id: number) {
    recentChats = recentChats.filter((c) => c.id !== id);
    activeMenu = null;
  }

  function deleteFile(name: string) {
    files = files.filter((f) => f.name !== name);
    activeMenu = null;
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

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      sendMessage();
    }
  }

  function adjustHeight() {
    if (textareaRef) {
      textareaRef.style.height = "auto";
      textareaRef.style.height = textareaRef.scrollHeight + "px";
    }
  }

  let currentChatId = $state<number | null>(null);

  async function selectChat(id: number) {
    currentChatId = id;
    try {
      // FIX: Add <any[]> generic to invoke
      const history = await invoke<any[]>("get_messages", { chatId: id });

      chatHistory = history.map((m) => ({
        role: m.role,
        text: m.content,
      }));
      scrollToBottom();
    } catch (err) {
      console.error(err);
    }
  }

  async function sendMessage() {
    // 1. Remove '!currentChatId' from this check so it doesn't block you
    if (!message.trim() || isThinking) return;

    // 2. If no chat is selected, create one automatically
    if (!currentChatId) {
      await startNewChat();

      // If startNewChat didn't set the ID (depending on your implementation),
      // grab the ID of the most recent chat we just created.
      if (!currentChatId && recentChats.length > 0) {
        // Assuming your DB sorts by newest or oldest, pick the appropriate one.
        // Here we pick the last one in the list as a fallback.
        currentChatId = recentChats[recentChats.length - 1].id;
      }
    }

    const userText = message;
    chatHistory.push({ role: "user", text: userText });

    // SAVE USER MESSAGE TO DB
    await invoke("save_message", {
      chatId: currentChatId,
      role: "user",
      content: userText,
    });

    message = "";
    isThinking = true;
    scrollToBottom();

    try {
      const response = await invoke("ask_ollama", { prompt: userText });
      chatHistory.push({ role: "assistant", text: response as string });

      // SAVE AI MESSAGE TO DB
      await invoke("save_message", {
        chatId: currentChatId,
        role: "assistant",
        content: response as string,
      });

      scrollToBottom();
    } catch (error) {
      console.error(error);
    } finally {
      isThinking = false;
    }
  }

  // Update your sendMessage to save to the DB
  // async function sendMessage() {
  //   if (!message.trim() || isThinking || !currentChatId) return;

  //   const userText = message;
  //   chatHistory.push({ role: "user", text: userText });

  //   // SAVE USER MESSAGE TO DB
  //   await invoke("save_message", {
  //     chatId: currentChatId,
  //     role: "user",
  //     content: userText,
  //   });

  //   message = "";
  //   isThinking = true;
  //   scrollToBottom();

  //   try {
  //     const response = await invoke("ask_ollama", { prompt: userText });
  //     chatHistory.push({ role: "assistant", text: response as string });

  //     // SAVE AI MESSAGE TO DB
  //     await invoke("save_message", {
  //       chatId: currentChatId,
  //       role: "assistant",
  //       content: response as string,
  //     });

  //     scrollToBottom();
  //   } catch (error) {
  //     // ... handle error ...
  //   } finally {
  //     isThinking = false;
  //   }
  // }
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
            {#each recentChats as chat}
              <div
                class="group relative flex items-center justify-between px-3 py-2 rounded-md hover:bg-zinc-800/50 transition"
              >
                <button
                  class="text-left truncate text-zinc-400 hover:text-zinc-200 text-xs flex-1"
                  >{chat.title}</button
                >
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
                <button
                  onclick={(e) => {
                    e.stopPropagation();
                    activeMenu = activeMenu === file.name ? null : file.name;
                  }}
                  class="opacity-0 group-hover:opacity-100 p-1 hover:bg-zinc-700 rounded text-zinc-400 hover:text-white transition"
                  >⋮</button
                >
                {#if activeMenu === file.name}
                  <div
                    class="absolute right-0 top-8 z-50 w-32 bg-zinc-900 border border-zinc-700 rounded-lg shadow-xl overflow-hidden animate-in fade-in zoom-in-95 duration-100"
                  >
                    <button
                      onclick={(e) => {
                        e.stopPropagation();
                        deleteFile(file.name);
                      }}
                      class="w-full text-left px-4 py-2 text-xs text-red-400 hover:bg-red-500/10 transition"
                      >🗑 Delete</button
                    >
                  </div>
                {/if}
              </div>
            {/each}
            <button
              onclick={(e) => {
                e.stopPropagation();
                handleUpload();
              }}
              class="w-full mt-2 py-2 border border-dashed border-zinc-700 text-zinc-500 hover:text-zinc-300 hover:border-zinc-500 rounded-md text-xs transition flex items-center justify-center gap-2"
              ><span>+ Add Document</span></button
            >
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
      {#each chatHistory as chat}
        <div
          class="flex {chat.role === 'user'
            ? 'justify-end'
            : 'justify-start'} animate-in fade-in slide-in-from-bottom-2 duration-300"
        >
          <div
            class="max-w-[85%] px-5 py-3.5 rounded-2xl leading-relaxed {chat.role ===
            'user'
              ? 'bg-blue-600 text-white'
              : 'bg-zinc-900 border border-zinc-800 text-zinc-300'}"
          >
            {#if chat.role === "user"}
              <p class="whitespace-pre-wrap">{chat.text}</p>
            {:else}
              <div class="prose prose-invert prose-sm max-w-none">
                {@html marked(chat.text)}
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
