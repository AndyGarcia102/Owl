<script>
  import "../app.css";
  let { children } = $props();
</script>

<div
  class="h-screen w-screen overflow-hidden bg-zinc-950 text-zinc-100 antialiased"
>
  {@render children()}
</div>
