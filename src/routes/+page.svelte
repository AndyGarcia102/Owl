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
      let combinedFileContent = "";
      let combinedUiTags = "";

      // 1. Loop through ALL files
      for (const file of files) {
        try {
          console.log("Reading:", file.name);
          const content = await invoke<string>("read_file_content", {
            path: file.path,
          });

          // Append to the AI prompt
          combinedFileContent += `
          File Name: "${file.name}"
          <file_content>
          ${content}
          </file_content>
          -----------------------------------
          `;

          // Append to the UI display (Creates a card for each file)
          combinedUiTags += `[File: ${file.name}]\n`;
        } catch (err) {
          console.error(`Error reading ${file.name}:`, err);
          // Optional: Add a visual error to the chat
          combinedUiTags += `[Error: Failed to read ${file.name}]\n`;
        }
      }

      // 2. Construct final messages
      if (combinedFileContent) {
        finalPrompt = `I have uploaded the following files:\n${combinedFileContent}\n\nUser Question: ${userText}`;
        // Put the file cards at the top of the message
        uiDisplayContent = `${combinedUiTags}\n\n${userText}`;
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

  // --- UI HELPER: Transform text tags into UI cards ---
  function enhanceMessageContent(content: string): string {
    // Regex to find "[File: filename.ext]"
    return content.replace(/\[File: (.*?)\]/g, (match, filename) => {
      const ext = filename.split(".").pop()?.toLowerCase() || "";

      // --- 1. Determine Type & Styling ---
      let typeLabel = "File";
      let iconClass = "text-zinc-400 bg-zinc-700/50"; // Default Gray

      // Word / Docs
      if (["docx", "doc"].includes(ext)) {
        typeLabel = "Doc";
        iconClass = "text-blue-400 bg-blue-900/20";
      }
      // Text / Code
      else if (["txt", "md", "rs", "ts", "js", "json"].includes(ext)) {
        typeLabel = "Plain Text";
        iconClass = "text-zinc-300 bg-zinc-700/50";
      }
      // PDF
      else if (ext === "pdf") {
        typeLabel = "PDF";
        iconClass = "text-red-400 bg-red-900/20";
      }

      // --- 2. Render the "Gemini-style" Card ---
      // We use 'inline-flex' so multiple files sit side-by-side
      return `
      <div class="inline-flex items-center gap-3 p-3 pr-8 my-2 mr-2 rounded-2xl bg-zinc-800 border border-zinc-700/60 shadow-sm hover:bg-zinc-750 transition-colors select-none group min-w-[200px]">
        
        <div class="w-10 h-10 rounded-lg flex items-center justify-center shrink-0 ${iconClass} border border-white/5">
          <svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
            <path d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z"/>
            <polyline points="14 2 14 8 20 8"/>
            ${["docx", "doc"].includes(ext) ? '<path d="M8 13h8"/><path d="M8 17h8"/><path d="M8 9h8"/>' : ""} 
          </svg>
        </div>
        
        <div class="flex flex-col text-left">
          <span class="text-sm font-medium text-zinc-200 truncate max-w-[140px]" title="${filename}">
            ${filename}
          </span>
          <span class="text-[11px] text-zinc-500 font-medium tracking-wide">
            ${typeLabel}
          </span>
        </div>
      </div>
    `;
    });
  }

  async function handleUpload() {
    try {
      const selected = await open({
        multiple: true, // Set to true if you want multiple
        directory: false,
        filters: [
          {
            name: "Documents",
            extensions: ["pdf", "txt", "md", "rs", "js", "ts", "docx"],
          },
        ],
      });

      if (selected) {
        // 'selected' is a string path (or array of paths if multiple: true)
        const paths = Array.isArray(selected) ? selected : [selected];
        // 3. Map all paths to your file object structure
        const newFiles = paths.map((path) => ({
          name: path.split(/[\\/]/).pop() || "File",
          path: path,
          status: "ready",
        }));

        // 4. Append to existing files instead of overwriting
        files = [...files, ...newFiles];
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

  function removeFile(index: number) {
    // Filter out the file at the specific index
    files = files.filter((_, i) => i !== index);
  }

  // Extract filenames from the message string
  function extractFiles(content: string): string[] {
    const matches = [...content.matchAll(/\[File: (.*?)\]/g)];
    return matches.map((m) => m[1]);
  }

  // Remove file tags to get the clean user text
  function cleanText(content: string): string {
    return content.replace(/\[File: .*?\]/g, "").trim();
  }

  // Re-use your styling logic to generate a card HTML string
  function getFileIcon(filename: string) {
    const ext = filename.split(".").pop()?.toLowerCase() || "";
    let iconClass = "text-zinc-400 bg-zinc-700/50";

    if (["docx", "doc"].includes(ext))
      iconClass = "text-blue-400 bg-blue-900/20";
    else if (["pdf"].includes(ext)) iconClass = "text-red-400 bg-red-900/20";
    else if (["txt", "md", "rs", "ts", "js"].includes(ext))
      iconClass = "text-zinc-300 bg-zinc-700/50";

    return { ext, iconClass };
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
        {@const text =
          msg.role === "user" ? cleanText(msg.content) : msg.content}
        {@const fileNames =
          msg.role === "user" ? extractFiles(msg.content) : []}

        <div
          class="flex flex-col mb-6 {msg.role === 'user'
            ? 'items-end'
            : 'items-start'} animate-in fade-in slide-in-from-bottom-2 duration-300"
        >
          {#if fileNames.length > 0}
            <div
              class="flex flex-wrap gap-2 mb-2 {msg.role === 'user'
                ? 'justify-end'
                : 'justify-start'}"
            >
              {#each fileNames as filename}
                {@const { iconClass } = getFileIcon(filename)}
                <div
                  class="flex items-center gap-3 p-3 rounded-2xl bg-zinc-800 border border-zinc-700/60 shadow-sm max-w-[250px]"
                >
                  <div
                    class="w-10 h-10 rounded-lg flex items-center justify-center shrink-0 {iconClass} border border-white/5"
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
                      <path
                        d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z"
                      />
                      <polyline points="14 2 14 8 20 8" />
                    </svg>
                  </div>
                  <div class="flex flex-col text-left overflow-hidden">
                    <span
                      class="text-sm font-medium text-zinc-200 truncate"
                      title={filename}
                    >
                      {filename}
                    </span>
                    <span
                      class="text-[10px] text-zinc-500 uppercase font-bold tracking-wider"
                      >Attachment</span
                    >
                  </div>
                </div>
              {/each}
            </div>
          {/if}

          {#if text || msg.role === "assistant"}
            <div
              class="max-w-[85%] px-5 py-3.5 rounded-2xl leading-relaxed shadow-md
        {msg.role === 'user'
                ? 'bg-blue-600 text-white rounded-tr-sm'
                : 'bg-zinc-900 border border-zinc-800 text-zinc-300 rounded-tl-sm'}"
            >
              {#if msg.role === "user"}
                <p class="whitespace-pre-wrap">{text}</p>
              {:else}
                <div class="prose prose-invert prose-sm max-w-none">
                  {@html marked(text)}
                </div>
              {/if}
            </div>
          {/if}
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
          class="bg-zinc-900 border border-zinc-800 rounded-3xl focus-within:border-zinc-600 focus-within:bg-zinc-900/80 transition shadow-2xl flex flex-col relative z-0"
        >
          {#if files.length > 0}
            <div
              class="flex gap-2 px-4 pt-4 overflow-x-auto scrollbar-hide z-10"
            >
              {#each files as file, i}
                <div
                  class="flex items-center gap-2 bg-zinc-800 border border-zinc-700/50 rounded-xl px-3 py-2 shrink-0 animate-in fade-in slide-in-from-bottom-2 duration-200"
                >
                  <div class="bg-zinc-700/50 p-1.5 rounded-lg text-zinc-400">
                    <svg
                      xmlns="http://www.w3.org/2000/svg"
                      width="14"
                      height="14"
                      viewBox="0 0 24 24"
                      fill="none"
                      stroke="currentColor"
                      stroke-width="2"
                      stroke-linecap="round"
                      stroke-linejoin="round"
                      ><path
                        d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z"
                      /><polyline points="14 2 14 8 20 8" /></svg
                    >
                  </div>

                  <span
                    class="text-xs text-zinc-200 font-medium max-w-[120px] truncate"
                  >
                    {file.name}
                  </span>

                  <button
                    onclick={(e) => {
                      e.stopPropagation(); // <--- PREVENTS OPENING FILE DIALOG
                      removeFile(i);
                    }}
                    class="ml-1 p-1 hover:bg-zinc-700 text-zinc-500 hover:text-red-400 rounded-full transition cursor-pointer"
                    title="Remove"
                  >
                    <svg
                      xmlns="http://www.w3.org/2000/svg"
                      width="14"
                      height="14"
                      viewBox="0 0 24 24"
                      fill="none"
                      stroke="currentColor"
                      stroke-width="2"
                      stroke-linecap="round"
                      stroke-linejoin="round"
                      ><line x1="18" y1="6" x2="6" y2="18"></line><line
                        x1="6"
                        y1="6"
                        x2="18"
                        y2="18"
                      ></line></svg
                    >
                  </button>
                </div>
              {/each}
            </div>
          {/if}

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
              class="w-10 h-10 rounded-full hover:bg-zinc-800 text-zinc-400 hover:text-white transition flex items-center justify-center relative z-20"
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
            </button>

            <button
              onclick={sendMessage}
              disabled={(!message.trim() && files.length === 0) || isThinking}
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
