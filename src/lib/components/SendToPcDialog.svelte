<script lang="ts">
  import { onMount } from "svelte";
  import { fade, scale } from "svelte/transition";
  import { api, errorMessage, type PhoneCode } from "$lib/api";
  import { format, i18n } from "$lib/i18n/index.svelte";
  import { motion } from "$lib/motion";
  import { player } from "$lib/state/player.svelte";

  interface Props {
    onclose: () => void;
  }

  let { onclose }: Props = $props();
  let offer = $state<PhoneCode | null>(null);
  let error = $state<string | null>(null);
  let seconds = $state(90);

  onMount(() => {
    const timer = setInterval(() => {
      if (!offer) return;
      seconds = Math.max(0, Math.ceil((offer.expiresAtMs - Date.now()) / 1000));
    }, 250);
    api
      .handoffPhoneStart(player.transfer())
      .then((next) => {
        offer = next;
        seconds = Math.max(0, Math.ceil((next.expiresAtMs - Date.now()) / 1000));
      })
      .catch((err) => {
        error = errorMessage(err);
      });
    return () => {
      clearInterval(timer);
      void api.handoffPhoneStop();
    };
  });
</script>

<svelte:window onkeydown={(event) => event.key === "Escape" && onclose()} />

<div class="backdrop" transition:fade={motion(180)} onclick={onclose} aria-hidden="true"></div>
<div class="dialog" role="dialog" aria-modal="true" aria-labelledby="to-pc-title" transition:scale={motion(260, { start: 0.97 })}>
  <h2 id="to-pc-title">{i18n.t.handoff.showCode}</h2>
  <p class="body">{i18n.t.handoff.showBody}</p>
  {#if offer}
    <p class="code">{offer.code}</p>
    <p class="expires">{format(i18n.t.handoff.expires, { seconds })}</p>
  {:else if !error}
    <p class="body">{i18n.t.handoff.working}</p>
  {/if}
  {#if error}
    <p class="error">{error}</p>
  {/if}
  <div class="actions">
    <button class="pill-button secondary" onclick={onclose}>{i18n.t.handoff.close}</button>
  </div>
</div>

<style>
  .backdrop { position: fixed; inset: 0; z-index: var(--layer-dialog); background: rgb(0 0 0 / 0.55); }
  .dialog {
    padding: 28px; border-radius: var(--radius-panel);
    background: var(--surface-raised); box-shadow: var(--shadow);
  }
  h2 { font-size: 20px; font-weight: 700; }
  .body, .expires { margin-top: 8px; color: var(--text-muted); line-height: 1.5; }
  .code {
    margin-top: 18px; text-align: center; font-size: 40px; font-weight: 750;
    letter-spacing: 0.28em; font-variant-numeric: tabular-nums;
  }
  .error { margin-top: 8px; color: var(--danger); font-size: 13px; }
  .actions { display: flex; justify-content: flex-end; margin-top: 16px; }
</style>
