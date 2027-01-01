<script lang="ts">
  import { onMount } from "svelte";
  import { fade, scale } from "svelte/transition";
  import { api, errorMessage } from "$lib/api";
  import { i18n } from "$lib/i18n/index.svelte";
  import { motion } from "$lib/motion";
  import { library } from "$lib/state/library.svelte";
  import { player } from "$lib/state/player.svelte";
  import { toasts } from "$lib/state/toasts.svelte";

  interface Props {
    onclose: () => void;
  }

  let { onclose }: Props = $props();
  let digits = $state("");
  let error = $state<string | null>(null);
  let working = $state(false);
  let input: HTMLInputElement;

  onMount(() => input.focus());

  function explain(message: string): string {
    if (message.includes("locked")) return i18n.t.handoff.locked;
    if (message.includes("not found") || message.includes("invalid code")) return i18n.t.handoff.missing;
    if (message.includes("expired") || message.includes("used")) return i18n.t.handoff.expired;
    if (message.includes("denied")) return i18n.t.handoff.denied;
    return message;
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    const code = digits.replace(/\D/g, "");
    if (code.length !== 6) {
      error = i18n.t.handoff.invalid;
      return;
    }
    working = true;
    error = null;
    try {
      const transfer = await api.handoffPhoneReceive(code);
      if (transfer.includesLibrary && transfer.library) {
        const snapshot = await api.libraryMerge(transfer.library);
        library.applySnapshot(snapshot);
      }
      player.adoptTransfer(transfer);
      toasts.show(i18n.t.handoff.received);
      onclose();
    } catch (err) {
      error = explain(errorMessage(err));
    } finally {
      working = false;
    }
  }
</script>

<svelte:window onkeydown={(event) => event.key === "Escape" && onclose()} />

<div class="backdrop" transition:fade={motion(180)} onclick={onclose} aria-hidden="true"></div>
<div class="dialog" role="dialog" aria-modal="true" aria-labelledby="from-phone-title" transition:scale={motion(260, { start: 0.97 })}>
<form onsubmit={submit}>
  <h2 id="from-phone-title">{i18n.t.handoff.enterCode}</h2>
  <p class="body">{i18n.t.handoff.enterBody}</p>
  <label>
    {i18n.t.handoff.codeLabel}
    <input
      inputmode="numeric"
      autocomplete="one-time-code"
      maxlength="6"
      bind:this={input}
      bind:value={digits}
      placeholder="000000"
    />
  </label>
  {#if error}<p class="error">{error}</p>{/if}
  <div class="actions">
    <button class="pill-button secondary" type="button" onclick={onclose}>{i18n.t.handoff.close}</button>
    <button class="pill-button primary" type="submit" disabled={working}>{working ? i18n.t.handoff.working : i18n.t.handoff.receiveAction}</button>
  </div>
</form>
</div>

<style>
  .backdrop { position: fixed; inset: 0; z-index: var(--layer-dialog); background: rgb(0 0 0 / 0.55); }
  .dialog {
    padding: 28px; border-radius: var(--radius-panel);
    background: var(--surface-raised); box-shadow: var(--shadow);
  }
  form { display: contents; }
  h2 { font-size: 20px; font-weight: 700; }
  .body { margin-top: 8px; color: var(--text-muted); line-height: 1.5; }
  label { display: grid; grid-template-columns: minmax(0, 1fr); gap: 6px; margin-top: 16px; color: var(--text-muted); font-size: 13px; }
  input {
    width: 100%; min-width: 0;
    border: 1px solid var(--line); border-radius: 12px; background: var(--surface);
    color: var(--text); font: inherit; font-size: 28px; letter-spacing: 0.28em; text-align: center;
    padding: 10px 12px;
  }
  .error { margin-top: 8px; color: var(--danger); font-size: 13px; }
  .actions { display: flex; justify-content: flex-end; flex-wrap: wrap; gap: 8px; margin-top: 16px; }
</style>
