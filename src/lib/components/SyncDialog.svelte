<script lang="ts">
  import { memoApi } from '../api';
  import type { SyncServerHealth, SyncStatus } from '../types';

  interface Props {
    status: SyncStatus;
    onStatusChange: (next: SyncStatus) => void;
    onSyncedRefresh: () => Promise<void>;
    onNotify: (msg: string) => void;
  }

  let { status, onStatusChange, onSyncedRefresh, onNotify }: Props = $props();

  let dialogEl = $state<HTMLDialogElement | null>(null);
  let pressedOutside = false;

  let mode = $state<'login' | 'register'>('login');
  let serverUrl = $state('');
  let email = $state('');
  let password = $state('');
  let inviteCode = $state('');
  let showPassword = $state(false);
  let submitting = $state(false);
  let syncingNow = $state(false);
  let formError = $state('');
  let serverHealth = $state<SyncServerHealth | null>(null);

  const isNative = memoApi.isNative();

  export function open(): void {
    formError = '';
    password = '';
    if (status.server_url && !serverUrl) {
      serverUrl = status.server_url;
    }
    if (status.email && !email) {
      email = status.email;
    }
    if (dialogEl && !dialogEl.open) {
      dialogEl.showModal();
    }
  }

  export function close(): void {
    dialogEl?.close();
  }

  function isPointerOutside(e: PointerEvent): boolean {
    if (!dialogEl) return false;
    const r = dialogEl.getBoundingClientRect();
    return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
  }

  function formatLastSynced(ts: number | null): string {
    if (!ts) return '尚未完成同步';
    const diff = Date.now() - ts;
    if (diff < 60_000) return '刚刚';
    if (diff < 3_600_000) return `${Math.floor(diff / 60_000)} 分钟前`;
    const d = new Date(ts);
    const pad = (n: number) => String(n).padStart(2, '0');
    return `${d.getMonth() + 1}月${d.getDate()}日 ${pad(d.getHours())}:${pad(d.getMinutes())}`;
  }

  function statusSummary(s: SyncStatus): { label: string; color: string } {
    if (!s.configured) return { label: '未登录', color: 'var(--m-muted)' };
    if (s.state === 'syncing') return { label: '正在同步…', color: 'var(--m-accent)' };
    if (s.state === 'error') return { label: '同步异常', color: 'var(--m-danger)' };
    if (s.state === 'offline') return { label: '离线待同步', color: 'var(--m-accent)' };
    if (s.pending_count > 0) return { label: `待同步 (${s.pending_count})`, color: 'var(--m-accent)' };
    return { label: '已同步', color: 'var(--m-success)' };
  }

  async function probeServerHealth(): Promise<void> {
    if (!isNative || !serverUrl.trim()) return;
    try {
      serverHealth = await memoApi.checkSyncServer(serverUrl.trim());
      if (!serverHealth.allow_register && mode === 'register') {
        mode = 'login';
      }
    } catch {
      serverHealth = null;
    }
  }

  async function handleSubmit(e: SubmitEvent): Promise<void> {
    e.preventDefault();
    if (submitting) return;
    formError = '';

    const cleanUrl = serverUrl.trim();
    const cleanEmail = email.trim();
    if (!cleanUrl || !cleanEmail || !password) {
      formError = '请完整填写服务器地址、邮箱与密码';
      return;
    }
    if (mode === 'register' && password.length < 8) {
      formError = '注册密码长度需至少 8 位';
      return;
    }

    submitting = true;
    try {
      const next =
        mode === 'register'
          ? await memoApi.syncRegister({
              serverUrl: cleanUrl,
              email: cleanEmail,
              password,
              inviteCode: inviteCode.trim() || null,
            })
          : await memoApi.syncLogin({
              serverUrl: cleanUrl,
              email: cleanEmail,
              password,
            });
      password = '';
      inviteCode = '';
      onStatusChange(next);
      await onSyncedRefresh();
      onNotify(mode === 'register' ? '注册成功，已完成首次云端同步' : '登录成功，已完成云端同步');
    } catch (err) {
      formError = err instanceof Error ? err.message : String(err || '操作失败，请检查网络与服务器地址');
    } finally {
      submitting = false;
    }
  }

  async function handleSyncNow(): Promise<void> {
    if (syncingNow) return;
    syncingNow = true;
    formError = '';
    try {
      const next = await memoApi.syncNow();
      onStatusChange(next);
      await onSyncedRefresh();
      onNotify('已完成云端同步');
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err || '同步失败');
      formError = msg;
      const latest = await memoApi.getSyncStatus();
      onStatusChange(latest);
    } finally {
      syncingNow = false;
    }
  }

  async function handleLogout(): Promise<void> {
    if (submitting) return;
    submitting = true;
    formError = '';
    try {
      const next = await memoApi.syncLogout();
      onStatusChange(next);
      close();
      onNotify('已退出云端同步（本地备忘录已完整保留）');
    } catch (err) {
      formError = err instanceof Error ? err.message : String(err || '退出登录失败');
    } finally {
      submitting = false;
    }
  }

  const badge = $derived(statusSummary(status));
</script>

<!-- Native Cloud Sync Modal <dialog> (Modern Web Guidance) -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<dialog
  bind:this={dialogEl}
  closedby="any"
  aria-labelledby="sync-dialog-title"
  class="m-auto w-[min(400px,calc(100vw-32px))] rounded-2xl shadow-2xl"
  onpointerdown={(e) => {
    if (!('closedBy' in HTMLDialogElement.prototype)) {
      pressedOutside = isPointerOutside(e);
    }
  }}
  onpointerup={(e) => {
    if (!('closedBy' in HTMLDialogElement.prototype) && pressedOutside && isPointerOutside(e)) {
      dialogEl?.close();
    }
    pressedOutside = false;
  }}
>
  <div
    class="rounded-2xl border p-5 max-h-[calc(100dvh-32px)] overflow-y-auto thin-scroll"
    style="background: var(--m-card); border-color: var(--m-border); color: var(--m-fg);"
  >
    <!-- Header -->
    <div class="flex items-center justify-between gap-2 mb-4">
      <div class="flex items-center gap-2 min-w-0">
        <svg
          aria-hidden="true"
          width="18"
          height="18"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          stroke-width="1.9"
          stroke-linecap="round"
          stroke-linejoin="round"
          style="color: var(--m-accent);"
        >
          <path d="M17.5 19H9a7 7 0 1 1 6.71-9h1.79a4.5 4.5 0 1 1 0 9Z" />
        </svg>
        <h2 id="sync-dialog-title" class="text-[15px] min-[560px]:text-sm font-semibold truncate">云端同步</h2>
      </div>
      <button
        type="button"
        class="p-2 min-[560px]:p-1.5 rounded-lg transition-opacity hover:opacity-75"
        style="color: var(--m-muted);"
        aria-label="关闭云端同步弹窗"
        onclick={close}
      >
        <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
          <line x1="18" y1="6" x2="6" y2="18" />
          <line x1="6" y1="6" x2="18" y2="18" />
        </svg>
      </button>
    </div>

    {#if !isNative}
      <p class="text-sm min-[560px]:text-xs leading-relaxed mb-4" style="color: var(--m-muted);">
        当前处于浏览器预览模式。请在 macOS、Windows、iOS 或 Android 客户端中连接自建同步服务器以启用多端实时同步。
      </p>
      <div class="flex justify-end">
        <button
          type="button"
          class="px-4 py-2.5 min-[560px]:px-3.5 min-[560px]:py-1.5 rounded-xl min-[560px]:rounded-lg border text-sm min-[560px]:text-xs font-medium"
          style="background: var(--m-hover); border-color: var(--m-border); color: var(--m-fg);"
          onclick={close}
        >
          知道了
        </button>
      </div>
    {:else if status.configured}
      <!-- Logged-In Sync Status Panel -->
      <div
        class="rounded-xl border p-3.5 space-y-2.5 text-[13px] min-[560px]:text-xs mb-4"
        style="background: var(--m-bg); border-color: var(--m-border);"
      >
        <div class="flex items-center justify-between gap-2">
          <span style="color: var(--m-muted);">同步状态</span>
          <span class="inline-flex items-center gap-1.5 font-medium" style="color: {badge.color};">
            <span class="w-2 h-2 rounded-full" style="background: {badge.color};"></span>
            {badge.label}
          </span>
        </div>

        <div class="flex items-center justify-between gap-3">
          <span class="shrink-0" style="color: var(--m-muted);">当前账号</span>
          <span class="truncate font-medium" style="color: var(--m-fg);">{status.email}</span>
        </div>

        <div class="flex items-center justify-between gap-3">
          <span class="shrink-0" style="color: var(--m-muted);">服务器</span>
          <span class="truncate font-mono text-xs min-[560px]:text-[11px]" style="color: var(--m-fg);">
            {status.server_url}
          </span>
        </div>

        <div class="flex items-center justify-between gap-2">
          <span style="color: var(--m-muted);">实时推送</span>
          <span style="color: {status.ws_connected ? 'var(--m-success)' : 'var(--m-muted)'};">
            {status.ws_connected ? '已连接 (WebSocket)' : '等待重连'}
          </span>
        </div>

        <div class="flex items-center justify-between gap-2">
          <span style="color: var(--m-muted);">上次同步</span>
          <span class="tabular-nums" style="color: var(--m-fg);">
            {formatLastSynced(status.last_synced_at)}
          </span>
        </div>

        <div class="flex items-center justify-between gap-2">
          <span style="color: var(--m-muted);">待同步变更</span>
          <span class="tabular-nums" style="color: var(--m-fg);">{status.pending_count} 条</span>
        </div>
      </div>

      {#if formError || status.last_error}
        <p
          role="alert"
          class="mb-3 px-3 py-2 rounded-lg text-xs leading-relaxed"
          style="background: color-mix(in srgb, var(--m-danger) 10%, transparent); color: var(--m-danger);"
        >
          {formError || status.last_error}
        </p>
      {/if}

      <p class="text-xs min-[560px]:text-[11px] leading-relaxed mb-4" style="color: var(--m-muted);">
        退出登录仅断开云端连接，本机所有备忘录与文件夹均会完整保留。
      </p>

      <div class="flex items-center justify-between gap-2">
        <button
          type="button"
          disabled={submitting}
          class="px-3.5 py-2.5 min-[560px]:px-3 min-[560px]:py-1.5 rounded-xl min-[560px]:rounded-lg border text-sm min-[560px]:text-xs font-medium transition-opacity hover:opacity-85 disabled:opacity-50"
          style="background: transparent; border-color: var(--m-border); color: var(--m-danger);"
          onclick={() => void handleLogout()}
        >
          退出登录
        </button>

        <button
          type="button"
          disabled={syncingNow || status.state === 'syncing'}
          class="px-4 py-2.5 min-[560px]:px-3.5 min-[560px]:py-1.5 rounded-xl min-[560px]:rounded-lg text-sm min-[560px]:text-xs font-medium transition-opacity hover:opacity-90 disabled:opacity-60"
          style="background: var(--m-accent); color: #ffffff;"
          onclick={() => void handleSyncNow()}
        >
          {syncingNow || status.state === 'syncing' ? '同步中…' : '立即同步'}
        </button>
      </div>
    {:else}
      <!-- Logged-Out Login / Register Form -->
      <div
        class="grid grid-cols-2 p-0.5 rounded-xl border mb-4 text-sm min-[560px]:text-xs"
        style="background: var(--m-bg); border-color: var(--m-border);"
        role="tablist"
        aria-label="登录或注册"
      >
        <button
          type="button"
          role="tab"
          aria-selected={mode === 'login'}
          class="py-2 min-[560px]:py-1.5 rounded-[10px] font-medium transition-colors"
          style="background: {mode === 'login' ? 'var(--m-card)' : 'transparent'}; color: {mode === 'login' ? 'var(--m-fg)' : 'var(--m-muted)'};"
          onclick={() => {
            mode = 'login';
            formError = '';
          }}
        >
          登录账号
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={mode === 'register'}
          class="py-2 min-[560px]:py-1.5 rounded-[10px] font-medium transition-colors"
          style="background: {mode === 'register' ? 'var(--m-card)' : 'transparent'}; color: {mode === 'register' ? 'var(--m-fg)' : 'var(--m-muted)'};"
          onclick={() => {
            mode = 'register';
            formError = '';
          }}
        >
          注册新账号
        </button>
      </div>

      <form class="space-y-3" onsubmit={(e) => void handleSubmit(e)}>
        <div>
          <label for="sync-server-url" class="block text-[13px] min-[560px]:text-xs font-medium mb-1" style="color: var(--m-muted);">
            服务器地址
          </label>
          <input
            id="sync-server-url"
            name="server_url"
            type="url"
            inputmode="url"
            autocomplete="url"
            spellcheck="false"
            enterkeyhint="next"
            required
            placeholder="https://memo.example.com"
            bind:value={serverUrl}
            onblur={() => void probeServerHealth()}
            class="w-full px-3 py-2.5 min-[560px]:py-2 rounded-xl border text-base min-[560px]:text-xs outline-none transition-colors"
            style="background: var(--m-bg); border-color: var(--m-border); color: var(--m-fg);"
          />
          {#if serverHealth}
            <p class="mt-1 text-xs min-[560px]:text-[11px]" style="color: var(--m-success);">
              服务器已连通 (v{serverHealth.version}){serverHealth.invite_code_required ? ' · 注册需填写邀请码' : ''}
            </p>
          {/if}
        </div>

        <div>
          <label for="sync-email" class="block text-[13px] min-[560px]:text-xs font-medium mb-1" style="color: var(--m-muted);">
            邮箱
          </label>
          <input
            id="sync-email"
            name="email"
            type="email"
            autocomplete="username"
            spellcheck="false"
            enterkeyhint="next"
            required
            placeholder="you@example.com"
            bind:value={email}
            class="w-full px-3 py-2.5 min-[560px]:py-2 rounded-xl border text-base min-[560px]:text-xs outline-none transition-colors"
            style="background: var(--m-bg); border-color: var(--m-border); color: var(--m-fg);"
          />
        </div>

        <div>
          <label for="sync-password" class="block text-[13px] min-[560px]:text-xs font-medium mb-1" style="color: var(--m-muted);">
            密码{mode === 'register' ? '（至少 8 位）' : ''}
          </label>
          <div class="relative flex items-center">
            <input
              id="sync-password"
              name="password"
              type={showPassword ? 'text' : 'password'}
              autocomplete={mode === 'register' ? 'new-password' : 'current-password'}
              enterkeyhint={mode === 'register' ? 'next' : 'done'}
              minlength={mode === 'register' ? 8 : 1}
              required
              placeholder="输入密码"
              bind:value={password}
              class="w-full pl-3 pr-14 min-[560px]:pr-12 py-2.5 min-[560px]:py-2 rounded-xl border text-base min-[560px]:text-xs outline-none transition-colors"
              style="background: var(--m-bg); border-color: var(--m-border); color: var(--m-fg);"
            />
            <button
              type="button"
              class="absolute right-2 px-2 py-1.5 min-[560px]:px-1.5 min-[560px]:py-1 text-xs min-[560px]:text-[11px] rounded hover:opacity-80"
              style="color: var(--m-muted);"
              aria-label={showPassword ? '隐藏密码' : '显示密码'}
              onclick={() => (showPassword = !showPassword)}
            >
              {showPassword ? '隐藏' : '显示'}
            </button>
          </div>
        </div>

        {#if mode === 'register'}
          <div>
            <label for="sync-invite-code" class="block text-[13px] min-[560px]:text-xs font-medium mb-1" style="color: var(--m-muted);">
              邀请码{serverHealth?.invite_code_required ? '（必填）' : '（可选）'}
            </label>
            <input
              id="sync-invite-code"
              name="invite_code"
              type="text"
              autocomplete="off"
              spellcheck="false"
              enterkeyhint="done"
              required={Boolean(serverHealth?.invite_code_required)}
              placeholder="若服务端开启邀请码则填写"
              bind:value={inviteCode}
              class="w-full px-3 py-2.5 min-[560px]:py-2 rounded-xl border text-base min-[560px]:text-xs outline-none transition-colors"
              style="background: var(--m-bg); border-color: var(--m-border); color: var(--m-fg);"
            />
          </div>
        {/if}

        {#if formError}
          <p
            role="alert"
            class="px-3 py-2 rounded-lg text-xs leading-relaxed"
            style="background: color-mix(in srgb, var(--m-danger) 10%, transparent); color: var(--m-danger);"
          >
            {formError}
          </p>
        {/if}

        <p class="text-xs min-[560px]:text-[11px] leading-relaxed" style="color: var(--m-muted);">
          首次登录会自动合并本机已有离线备忘录，确保本地数据零丢失。
        </p>

        <div class="pt-1 flex items-center justify-end gap-2">
          <button
            type="button"
            class="px-4 py-2.5 min-[560px]:px-3 min-[560px]:py-1.5 rounded-xl min-[560px]:rounded-lg border text-sm min-[560px]:text-xs font-medium transition-opacity hover:opacity-85"
            style="background: var(--m-hover); border-color: var(--m-border); color: var(--m-fg);"
            onclick={close}
          >
            取消
          </button>
          <button
            type="submit"
            disabled={submitting}
            class="px-4 py-2.5 min-[560px]:py-1.5 rounded-xl min-[560px]:rounded-lg text-sm min-[560px]:text-xs font-medium transition-opacity hover:opacity-90 disabled:opacity-60"
            style="background: var(--m-accent); color: #ffffff;"
          >
            {submitting
              ? mode === 'register'
                ? '注册并同步中…'
                : '登录并同步中…'
              : mode === 'register'
                ? '注册并同步'
                : '登录并同步'}
          </button>
        </div>
      </form>
    {/if}
  </div>
</dialog>
