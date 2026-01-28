<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { invoke } from "@tauri-apps/api/core";
  import { marked } from "marked";
  import { tick, onMount } from "svelte";
  import { fly, fade } from "svelte/transition";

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

  // Sidebar State
  let isSidebarOpen = $state(true);
  let showSettingsMenu = $state(false);
  let showDeleteModal = $state(false);

  // ----- SideBar -----
  function toggleSidebar() {
    isSidebarOpen = !isSidebarOpen;
  }

  async function confirmDeleteAll() {
    try {
      await invoke("delete_all_chats");
      chats = []; // Clear UI list
      startNewChat(); // Reset View
      showDeleteModal = false; // Close Modal
      showSettingsMenu = false; // Close Menu
    } catch (err) {
      console.error("Failed to delete all chats:", err);
    }
  }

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
        // Note: Make sure your Rust `save_chat` returns the ID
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

    // --- Handle File Reading ---
    if (files.length > 0) {
      const file = files[0];
      try {
        const fileContent = await invoke<string>("read_file_content", {
          path: file.path,
        });
        // console.log(${fileContent});
        // Construct the prompt that the AI will see
        finalPrompt = `I have uploaded a file named "${file.name}". Please refer to the content inside the tags below as the files names content.
        <file_content>
        ${fileContent}
        </file_content>
        User Question: ${userText}`;

        // Construct the message the User will see in the UI
        uiDisplayContent = `[File: ${file.name}]\n${userText}`;
      } catch (err) {
        console.error("File read error:", err);
        messages = [
          ...messages,
          { role: "assistant", content: "Error reading file: " + err },
        ];
        return;
      }
    }

    // 3. Optimistic UI Update
    messages = [...messages, { role: "user", content: uiDisplayContent }];
    await scrollToBottom();

    // 4. Save User Message to DB
    // We save 'uiDisplayContent' so the DB isn't clogged with massive file text
    await invoke("save_message", {
      chatId: currentChatId,
      role: "user",
      content: uiDisplayContent,
    });

    // 5. Clear Files
    files = [];

    // 6. Trigger AI
    isThinking = true;
    try {
      if (currentChatId === null) throw new Error("Chat ID is null!");

      // --- FIX IS HERE ---
      // We pass 'finalPrompt' as the 'prompt' argument.
      // This matches the updated Rust function: ask_ollama(chat_id, prompt, app_handle)
      const response = await invoke<string>("ask_ollama", {
        chatId: currentChatId,
        prompt: finalPrompt, // <--- This sends the file content to the AI
      });

      const aiMsg: Message = { role: "assistant", content: response };
      messages = [...messages, aiMsg];

      // Save AI Response to DB
      await invoke("save_message", {
        chatId: currentChatId,
        role: "assistant",
        content: response,
      });

      await scrollToBottom();
    } catch (e) {
      console.error("Ollama Error:", e);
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
  class="flex h-screen w-screen overflow-hidden font-sans text-sm bg-black"
  onclick={() => {
    activeMenu = null;
    showSettingsMenu = false;
  }}
>
  {#if isSidebarOpen}
    <aside
      transition:fly={{ x: -250, duration: 250 }}
      class="w-[280px] bg-[#09090b] border-r border-zinc-800 flex flex-col h-full flex-shrink-0 z-20 relative"
    >
      <div class="p-4 pt-6">
        <div class="flex items-center justify-between mb-6 px-2">
          <button
            onclick={toggleSidebar}
            class="p-2 hover:bg-zinc-800 rounded-full text-zinc-400 hover:text-white transition"
            title="Close Sidebar"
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
              ><rect width="18" height="18" x="3" y="3" rx="2" /><path
                d="M9 3v18"
              /><path d="m15 9-3 3 3 3" /></svg
            >
          </button>

          <div class="flex items-center gap-2">
            <span class="font-bold text-lg text-zinc-200">Owl</span>
          </div>
        </div>

        <button
          onclick={startNewChat}
          class="w-full flex items-center gap-3 px-4 py-3 bg-zinc-800 hover:bg-zinc-700 text-zinc-200 rounded-full transition border border-zinc-700/50 mb-2 shadow-sm"
        >
          <span class="text-xl leading-none">+</span>
          <span class="text-sm font-medium">New Chat</span>
        </button>
      </div>

      <div class="flex-1 overflow-y-auto px-3 pb-2 custom-scrollbar">
        <div
          class="text-[11px] font-bold text-zinc-500 uppercase tracking-widest mb-2 px-3 mt-2"
        >
          Recent
        </div>

        <div class="space-y-1">
          {#each chats as chat}
            <div
              class="group relative flex items-center justify-between px-3 py-2 rounded-full transition cursor-pointer
              {currentChatId === chat.id
                ? 'bg-zinc-800/80 text-white'
                : 'hover:bg-zinc-800/50 text-zinc-400'}"
            >
              {#if editingChatId === chat.id}
                <input
                  bind:this={editInputRef}
                  bind:value={editingTitle}
                  onkeydown={handleRenameKeydown}
                  onblur={submitRename}
                  class="flex-1 bg-transparent text-white text-xs px-2 py-1 outline-none border-b border-blue-500"
                />
              {:else}
                <button
                  onclick={() => loadChat(chat.id)}
                  class="text-left truncate text-xs flex-1 pr-6"
                >
                  {chat.title}
                </button>

                <button
                  onclick={(e) => {
                    e.stopPropagation();
                    activeMenu = activeMenu === chat.id ? null : chat.id;
                  }}
                  class="opacity-0 group-hover:opacity-100 absolute right-2 p-1 hover:bg-zinc-600 rounded text-zinc-400 hover:text-white transition"
                  >⋮</button
                >

                {#if activeMenu === chat.id}
                  <div
                    class="absolute right-0 top-8 z-50 w-32 bg-zinc-800 border border-zinc-700 rounded-lg shadow-xl overflow-hidden animate-in fade-in zoom-in-95 duration-100"
                  >
                    <button
                      onclick={(e) => {
                        e.stopPropagation();
                        startRename(chat.id, chat.title);
                      }}
                      class="w-full text-left px-4 py-2 text-xs text-zinc-300 hover:bg-zinc-700 transition"
                      >✎ Rename</button
                    >

                    <button
                      onclick={(e) => {
                        e.stopPropagation();
                        deleteChat(chat.id);
                      }}
                      class="w-full text-left px-4 py-2 text-xs text-red-400 hover:bg-red-900/20 transition"
                      >🗑 Delete</button
                    >
                  </div>
                {/if}
              {/if}
            </div>
          {/each}
        </div>
      </div>

      <div class="p-3 border-t border-zinc-800 relative">
        <button
          onclick={(e) => {
            e.stopPropagation();
            showSettingsMenu = !showSettingsMenu;
          }}
          class="w-full flex items-center gap-3 px-3 py-2 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-200 rounded-lg transition"
        >
          <svg
            xmlns="http://www.w3.org/2000/svg"
            width="18"
            height="18"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
            ><path
              d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.38a2 2 0 0 0-.73-2.73l-.15-.1a2 2 0 0 1-1-1.72v-.51a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"
            /><circle cx="12" cy="12" r="3" /></svg
          >
          <span>More Actions</span>
        </button>

        {#if showSettingsMenu}
          <div
            transition:fly={{ y: 10, duration: 200 }}
            class="absolute bottom-12 left-3 right-3 bg-zinc-800 border border-zinc-700 rounded-xl shadow-2xl overflow-hidden z-50"
          >
            <button
              onclick={() => (showDeleteModal = true)}
              class="w-full flex items-center gap-3 px-4 py-3 text-red-400 hover:bg-red-900/20 hover:text-red-300 transition text-sm"
            >
              <svg
                xmlns="http://www.w3.org/2000/svg"
                width="16"
                height="16"
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                stroke-width="2"
                stroke-linecap="round"
                stroke-linejoin="round"
                ><path d="M3 6h18" /><path
                  d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"
                /><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2" /></svg
              >
              Delete all chats
            </button>
          </div>
        {/if}
      </div>
    </aside>
  {/if}

  <main class="flex-1 flex flex-col relative bg-[#09090b]">
    {#if !isSidebarOpen}
      <div
        class="absolute top-4 left-4 z-10"
        in:fade={{ delay: 300, duration: 200 }}
        out:fade={{ duration: 0 }}
      >
        <button
          onclick={toggleSidebar}
          class="p-2 bg-zinc-800 hover:bg-zinc-700 text-zinc-400 hover:text-white rounded-full shadow-lg transition"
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
            ><rect width="18" height="18" x="3" y="3" rx="2" /><path
              d="M9 3v18"
            /><path d="m15 9-3 3 3 3" /></svg
          >
        </button>
      </div>
    {/if}

    <div
      bind:this={chatContainer}
      class="flex-1 overflow-y-auto p-8 space-y-8 scroll-smooth"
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

    <div class="p-6 pb-8">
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
                ><path d="M5 12h14" /><path d="M12 5v14" /></svg
              >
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
              class="w-10 h-10 bg-white text-black rounded-full hover:bg-zinc-200 disabled:opacity-30 disabled:hover:bg-white transition flex items-center justify-center"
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

{#if showDeleteModal}
  <div
    class="fixed inset-0 z-[100] flex items-center justify-center bg-black/80 backdrop-blur-sm"
    transition:fade
  >
    <div
      class="bg-zinc-900 border border-zinc-800 rounded-3xl p-6 w-[400px] shadow-2xl transform transition-all scale-100"
    >
      <h2 class="text-xl font-medium text-zinc-100 mb-2">Delete all chats?</h2>
      <p class="text-zinc-400 text-sm mb-8 leading-relaxed">
        This will delete your entire chat history. This action cannot be undone.
      </p>

      <div class="flex justify-end gap-3">
        <button
          onclick={() => (showDeleteModal = false)}
          class="px-5 py-2.5 text-blue-400 hover:bg-zinc-800 rounded-full font-medium transition"
        >
          Cancel
        </button>
        <button
          onclick={confirmDeleteAll}
          class="px-5 py-2.5 bg-blue-600 hover:bg-blue-700 text-white rounded-full font-medium transition"
        >
          Delete
        </button>
      </div>
    </div>
  </div>
{/if}
