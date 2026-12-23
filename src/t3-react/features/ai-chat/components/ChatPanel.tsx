/**
 * ChatPanel — Main chat orchestrator for the AI Assistant page.
 *
 * Composes:
 *   - Header bar (title + New Chat button)
 *   - EmptyState (when no messages) / ChatMessage list
 *   - Streaming indicator during active generation
 *   - ChatInput (sticky bottom)
 *
 * Uses Fluent UI design tokens via shared AiChat.styles.
 */

import React, { useRef, useEffect, useCallback, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { ArrowDownRegular, BotSparkleRegular, AddRegular, WrenchRegular, SettingsRegular, ArrowExpandRegular, DismissRegular, ArrowSyncRegular, HistoryRegular, DeleteRegular } from '@fluentui/react-icons';
import { useAiChatStream } from '../hooks/useAiChatStream';
import { useChatHistory } from '../hooks/useChatHistory';
import { useMcpServers } from '../hooks/useMcpServers';
import { API_BASE_URL } from '../../../config/constants';
import { useChatStore } from '../../../store/chatStore';
import { useUIStore } from '../../../store/uiStore';
import { ChatMessage } from './ChatMessage';
import { ChatInput } from './ChatInput';
import { EmptyState } from './EmptyState';
import { ChatSidebar } from './ChatSidebar';
import { SettingsDrawer } from './SettingsDrawer';
import { ToolsDrawer } from './ToolsDrawer';
import { Popover, PopoverTrigger, PopoverSurface, Button } from '@fluentui/react-components';
import type { AiProviderSettings, ProviderType } from './SettingsDrawer';
import {
  isSettingsConfigured,
  loadProviderCache,
  loadSettings,
  saveProviderCache,
  saveSettings,
  SETTINGS_STORAGE_KEY,
} from '../services/aiSettingsStore';
import type { ProviderCache } from '../services/aiSettingsStore';
import styles from '../AiChat.module.css';

interface ChatPanelProps {
  variant?: 'full' | 'panel';
}

export const ChatPanel: React.FC<ChatPanelProps> = ({ variant = 'full' }) => {
  const isPanel = variant === 'panel';
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [toolsOpen, setToolsOpen] = useState(false);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [historyHoveredId, setHistoryHoveredId] = useState<string | null>(null);
  const [clearAllOpen, setClearAllOpen] = useState(false);
  const [aiSettings, setAiSettings] = useState<AiProviderSettings>(loadSettings);
  const [providerCache, setProviderCache] = useState<ProviderCache>(loadProviderCache);
  const isConfigured = isSettingsConfigured(aiSettings);

  // Load server-persisted settings on first mount. If the backend has a saved
  // configuration, use it and mirror it into localStorage so the UI stays
  // consistent. Otherwise keep the locally-saved (or empty) settings.
  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const res = await fetch(`${API_BASE_URL}/api/ai/settings`);
        if (!res.ok || cancelled) return;
        const data = await res.json();
        if (cancelled) return;
        const endpoint = typeof data?.endpoint === 'string' ? data.endpoint : '';
        const model = typeof data?.model === 'string' ? data.model : '';
        if (!endpoint.trim() || !model.trim()) return;
        const provider: ProviderType =
          data?.provider === 'anthropic' || data?.provider === 'gemini' || data?.provider === 'local'
            ? data.provider
            : 'local';
        // The server never returns the stored key; keep the one this browser
        // saved for the same provider and endpoint.
        const cache = loadProviderCache();
        const cached = cache[provider];
        const serverSettings: AiProviderSettings = {
          provider,
          endpoint,
          model,
          apiKey: cached && cached.endpoint === endpoint ? cached.apiKey || '' : '',
        };
        setAiSettings(serverSettings);
        localStorage.setItem(SETTINGS_STORAGE_KEY, JSON.stringify(serverSettings));
        cache[serverSettings.provider] = {
          endpoint: serverSettings.endpoint,
          model: serverSettings.model,
          apiKey: serverSettings.apiKey || '',
        };
        saveProviderCache(cache);
        setProviderCache(loadProviderCache());
      } catch {}
    })();
    return () => { cancelled = true; };
  }, []);

  const navigate = useNavigate();
  const setChatMode = useUIStore((s) => s.setChatMode);
  const setPreviousPageHash = useChatStore((s) => s.setPreviousPageHash);
  const previousPageHash = useChatStore((s) => s.previousPageHash);
  const storeSetMessages = useChatStore((s) => s.setMessages);
  const storeSetSessionId = useChatStore((s) => s.setSessionId);

  const handleBackToPanel = useCallback(() => {
    setChatMode('sidebar');
    const target = previousPageHash?.replace(/^#/, '') || '/t3000/dashboard';
    navigate(target.startsWith('/') ? target : `/${target}`);
  }, [setChatMode, previousPageHash, navigate]);

  const {
    sessions,
    activeSessionId,
    setActiveSessionId,
    deleteSession,
    refreshSessions,
    loadSessionMessages,
  } = useChatHistory();

  const {
    servers: mcpServers,
    addServer,
    removeServer,
    activateServer,
    testServer,
  } = useMcpServers();

  const {
    messages,
    isStreaming,
    streamingText,
    streamingSteps,
    activeToolCalls,
    sessionId,
    sendMessage,
    abort,
    clearSession,
  } = useAiChatStream(aiSettings, refreshSessions);

  const streamingBlocks = useChatStore((s) => s.streamingBlocks);
  const streamingStatus = useChatStore((s) => s.streamingStatus);
  // The provider only reports `waiting` once the server has accepted the request
  // and the socket is open — from then on silence means "model is thinking".
  const awaitingModel = streamingStatus?.phase === 'waiting';
  // Deltas clear `streamingStatus`, so it cannot be used alone: any content at all
  // proves the endpoint is reachable and silence afterwards is the model working.
  const receivedAnything =
    streamingText.length > 0 || streamingBlocks.length > 0 || streamingSteps.length > 0;
  const endpointAnswered = awaitingModel || receivedAnything;

  // Elapsed-time counter while a turn is in flight. The backend reports status
  // events, but if the endpoint is blackholed even those can take seconds — the
  // counter makes sure the UI never looks frozen.
  const [elapsedSec, setElapsedSec] = useState(0);
  useEffect(() => {
    if (!isStreaming) {
      setElapsedSec(0);
      return;
    }
    const started = Date.now();
    setElapsedSec(0);
    const id = window.setInterval(
      () => setElapsedSec(Math.floor((Date.now() - started) / 1000)),
      1000,
    );
    return () => window.clearInterval(id);
  }, [isStreaming]);

  // Sync backend session ID to history sidebar
  const prevStreamingRef = useRef(isStreaming);
  useEffect(() => {
    if (prevStreamingRef.current && !isStreaming && sessionId && messages.length > 0) {
      setActiveSessionId(sessionId);
      refreshSessions();
    }
    prevStreamingRef.current = isStreaming;
  }, [isStreaming, sessionId, messages.length, setActiveSessionId, refreshSessions]);

  const messagesEndRef = useRef<HTMLDivElement>(null);
  const messagesContainerRef = useRef<HTMLDivElement>(null);
  const [showScrollBtn, setShowScrollBtn] = useState(false);

  // ── Auto-scroll logic ──
  const isNearBottom = useCallback(() => {
    const el = messagesContainerRef.current;
    if (!el) return true;
    return el.scrollHeight - el.scrollTop - el.clientHeight < 120;
  }, []);

  useEffect(() => {
    const el = messagesContainerRef.current;
    if (!el) return;
    // Instant scroll during streaming to keep up with rapid updates
    el.scrollTop = el.scrollHeight;
  }, [messages, streamingText, streamingSteps]);

  // Show scroll-to-bottom button when not near bottom
  useEffect(() => {
    const el = messagesContainerRef.current;
    if (!el) return;
    const handleScroll = () => setShowScrollBtn(!isNearBottom());
    el.addEventListener('scroll', handleScroll, { passive: true });
    return () => el.removeEventListener('scroll', handleScroll);
  }, [isNearBottom]);

  const scrollToBottom = useCallback(() => {
    const el = messagesContainerRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, []);

  const handleInputResize = useCallback(() => {
    if (isNearBottom()) {
      scrollToBottom();
    }
  }, [isNearBottom, scrollToBottom]);

  const handleSendMessage = useCallback(
    (content: string) => {
      if (!isConfigured) {
        setSettingsOpen(true);
        return;
      }
      sendMessage(content);
    },
    [isConfigured, sendMessage],
  );

  const handleSelectQuestion = useCallback(
    (question: string) => handleSendMessage(question),
    [handleSendMessage],
  );

  const hasMessages = messages.length > 0;
  const showStreamingBubble = isStreaming && (streamingText || streamingSteps.length > 0 || Object.keys(activeToolCalls).length > 0);
  const showThinkingIndicator = isStreaming && !streamingText && streamingSteps.length === 0 && Object.keys(activeToolCalls).length === 0;

  const providerLabel = isConfigured ? `${aiSettings.provider}:${aiSettings.model}` : 'Not configured';

  const activeSessionTitle = activeSessionId
    ? sessions.find((s) => s.id === activeSessionId)?.title || ''
    : '';

  const handleNewChat = useCallback(() => {
    clearSession();
    setActiveSessionId(null);
  }, [clearSession, setActiveSessionId]);

  const handleSelectSession = useCallback(
    async (id: string) => {
      setActiveSessionId(id);
      // Point the chat store at this session so any follow-up message resumes
      // the SAME session (and file) instead of creating a new one.
      storeSetSessionId(id);
      const msgs = await loadSessionMessages(id);
      if (msgs.length > 0) {
        storeSetMessages(msgs);
        // Scroll to bottom after render
        setTimeout(() => {
          const el = messagesContainerRef.current;
          if (el) el.scrollTop = el.scrollHeight;
        }, 100);
      }
      refreshSessions();
    },
    [setActiveSessionId, storeSetSessionId, loadSessionMessages, storeSetMessages, refreshSessions],
  );

  const handleDeleteSession = useCallback(
    async (id: string) => {
      await deleteSession(id);
      if (activeSessionId === id) {
        storeSetMessages([]);
      }
      refreshSessions();
    },
    [deleteSession, refreshSessions, activeSessionId, storeSetMessages],
  );

  const handleClearAll = useCallback(() => {
    sessions.forEach((s) => deleteSession(s.id));
    storeSetMessages([]);
    setClearAllOpen(false);
  }, [sessions, deleteSession, storeSetMessages]);

  return (
    <div className={styles.layoutWrapper}>
      {/* ── Sidebar (hidden in overlay mode) ── */}
      {!isPanel && (
        <ChatSidebar
          collapsed={sidebarCollapsed}
          sessions={sessions}
          activeSessionId={activeSessionId}
          onToggleCollapse={() => setSidebarCollapsed(!sidebarCollapsed)}
          onNewChat={handleNewChat}
          onSelectSession={handleSelectSession}
          onDeleteSession={handleDeleteSession}
          onOpenSettings={() => setSettingsOpen(true)}
          mcpServers={mcpServers}
          onOpenTools={() => setToolsOpen(true)}
          onClearAll={handleClearAll}
          onBackToPanel={handleBackToPanel}
          builtInToolCount="50+"
        />
      )}

      {/* ── Main chat area ── */}
      <div className={styles.root}>
        {/* ── Compact toolbar (overlay mode) ── */}
        {isPanel && (
          <div className={styles.compactToolbar}>
            <button className={styles.compactToolbarBtn} onClick={handleNewChat} title="New chat">
              <AddRegular style={{ fontSize: 16 }} />
            </button>
            <button className={styles.compactToolbarBtn} onClick={() => setToolsOpen(true)} title="Tools">
              <WrenchRegular style={{ fontSize: 16 }} />
            </button>
            <button className={styles.compactToolbarBtn} onClick={() => setSettingsOpen(true)} title="Settings">
              <SettingsRegular style={{ fontSize: 16 }} />
            </button>
            <button className={styles.compactToolbarBtn} onClick={() => { refreshSessions(); setHistoryOpen(true); }} title="History">
              <HistoryRegular style={{ fontSize: 16 }} />
            </button>
            <span className={styles.compactToolbarLabel}>{providerLabel}</span>
            <button className={styles.compactToolbarBtn} onClick={() => { setPreviousPageHash(window.location.hash.replace(/^#/, '')); setChatMode('full'); navigate('/t3000/ai-chat'); }} title="Open full screen">
              <ArrowExpandRegular style={{ fontSize: 16 }} />
            </button>
            <button className={styles.compactToolbarBtn} onClick={() => setChatMode('hidden')} title="Hide AI">
              <DismissRegular style={{ fontSize: 16 }} />
            </button>
          </div>
        )}

        {/* ── Header — only visible when session is active ── */}
        {activeSessionTitle && (
          <div className={styles.header}>
            <div className={styles.headerTitle}>
              <BotSparkleRegular style={{ fontSize: 16 }} />
              <span>{activeSessionTitle}</span>
            </div>
            <div className={styles.headerActions} />
          </div>
        )}

        {/* ── Not-configured banner (fresh install) ── */}
        {!isConfigured && (
          <div
            style={{
              display: 'flex',
              alignItems: 'center',
              gap: 12,
              margin: '8px 16px 8px',
              padding: '8px 12px',
              borderLeft: '2px solid #0078d4',
              background: '#f0f6ff',
              fontSize: 12,
              color: '#323130',
            }}
          >
            <span style={{ flex: 1, lineHeight: 1.5 }}>
              <strong>AI assistant is not configured.</strong>{' '}
              Set your endpoint URL and model name to get started.
            </span>
            <Button size="small" appearance="primary" onClick={() => setSettingsOpen(true)}>
              Configure
            </Button>
          </div>
        )}

      {/* ── Messages area ── */}
      <div className={styles.messagesArea} ref={messagesContainerRef}>
        {!hasMessages ? (
          <EmptyState onSelectQuestion={handleSelectQuestion} variant={isPanel ? 'panel' : 'full'} />
        ) : (
          <>
            {messages.map((msg, i) => (
              <ChatMessage key={i} message={msg} />
            ))}

            {/* Thinking indicator — shows immediately before any steps arrive */}
            {showThinkingIndicator && (
              <div className={styles.messageWrapper}>
                <div className={styles.messageMeta}>
                  <span className={styles.messageRole}>Model</span>
                </div>
                <div className={styles.thinkingIndicator}>
                  <ArrowSyncRegular style={{ fontSize: 14 }} />
                  <span>
                    Thinking&hellip;{elapsedSec > 0 ? ` ${elapsedSec}s` : ''}
                  </span>
                </div>
              </div>
            )}

            {/* Streaming bubble */}
            {showStreamingBubble && (
              <>
                <ChatMessage
                  message={{
                    role: 'assistant',
                    content: streamingText,
                    thinkingSteps: streamingSteps,
                    messageBlocks: streamingBlocks.length > 0 ? streamingBlocks : undefined,
                    timestamp: Date.now(),
                    toolCalls: Object.values(activeToolCalls),
                  }}
                  isStreaming
                />
              </>
            )}

            {/* Progress / slow-endpoint feedback — visible whether or not steps exist */}
            {isStreaming && streamingStatus && (
              <div className={styles.thinkingStatus}>{streamingStatus.message}</div>
            )}
            {/*
              Two different situations, two different messages: once the server has
              answered (`phase: waiting`) silence means the model is still working —
              normal for a CPU-hosted model with a large prompt. Only while we are
              still dialing does 20 s of silence point at an unreachable endpoint.
            */}
            {isStreaming && elapsedSec >= (endpointAnswered ? 60 : 20) && (
              <div className={styles.thinkingSlowHint}>
                {endpointAnswered ? (
                  <>
                    The model is still working on your request &mdash; a large prompt can
                    take a few minutes on a CPU-hosted model. Press Stop to cancel.
                  </>
                ) : (
                  <>
                    Still waiting for the AI endpoint &mdash; it may be unreachable. Check
                    your internet connection, proxy or VPN, or switch the provider to
                    &ldquo;Local&rdquo; in Settings. You can also press Stop.
                  </>
                )}
              </div>
            )}

            <div ref={messagesEndRef} />
          </>
        )}

        {/* Scroll-to-bottom FAB */}
        {showScrollBtn && (
          <button
            className={styles.scrollButton}
            onClick={scrollToBottom}
            aria-label="Scroll to bottom"
          >
            <ArrowDownRegular style={{ fontSize: 16 }} />
          </button>
        )}
      </div>

      {/* ── Input bar ── */}
      <ChatInput
        onSend={handleSendMessage}
        onAbort={abort}
        isStreaming={isStreaming}
        onResize={handleInputResize}
        placeholder={
          !isConfigured
            ? 'Configure your AI endpoint and model to start chatting…'
            : isPanel
              ? 'Ask anything — AI can make mistakes. Verify critical data.'
              : undefined
        }
      />

      {/* ── Model info + disclaimer (hidden in panel mode) ── */}
      {!isPanel && (
        <button className={styles.modelInfoRow} onClick={() => setSettingsOpen(true)}>
          <span className={styles.modelInfoBadge}>{providerLabel}</span>
          <span className={styles.modelInfoHint}>
            AI can make mistakes. Always verify critical building data before taking action.
          </span>
        </button>
      )}

      {/* ── History Drawer (panel mode) ── */}
      {isPanel && historyOpen && (
        <>
          <div className={styles.historyOverlay} onClick={() => setHistoryOpen(false)} />
          <div className={styles.historyDrawer}>
            <div className={styles.historyDrawerHeader}>
              <span className={styles.historyDrawerTitle}>History</span>
              <button className={styles.historyDrawerClose} onClick={() => setHistoryOpen(false)} title="Close">
                <DismissRegular style={{ fontSize: 14 }} />
              </button>
            </div>
            <div className={styles.historyDrawerList}>
              {sessions.length === 0 ? (
                <div className={styles.historyDrawerEmpty}>No conversations yet</div>
              ) : (
                sessions.map((s) => (
                  <div
                    key={s.id}
                    className={`${styles.historyDrawerItem} ${s.id === activeSessionId ? styles.historyDrawerItemActive : ''}`}
                    onClick={() => { setActiveSessionId(s.id); setHistoryOpen(false); }}
                    onMouseEnter={() => setHistoryHoveredId(s.id)}
                    onMouseLeave={() => setHistoryHoveredId(null)}
                  >
                    <div className={styles.historyDrawerItemContent}>
                      <span className={styles.historyDrawerItemTitle}>{s.title || 'Untitled'}</span>
                      <span className={styles.historyDrawerItemMeta}>{s.created_at ? new Date(s.created_at).toLocaleDateString() : ''}</span>
                    </div>
                    {historyHoveredId === s.id && (
                      <button
                        className={styles.sidebarItemDelete}
                        onClick={(e) => { e.stopPropagation(); deleteSession(s.id); }}
                        title="Delete conversation"
                      >
                        <DeleteRegular fontSize={14} />
                      </button>
                    )}
                  </div>
                ))
              )}
            </div>
            <div className={styles.historyDrawerFooter}>
              <Popover open={clearAllOpen} onOpenChange={(_, d) => { if (!d.open) setClearAllOpen(false); }}>
                <PopoverTrigger disableButtonEnhancement>
                  <button className={styles.historyDrawerClearBtn} onClick={() => setClearAllOpen(true)}>
                    <DeleteRegular style={{ fontSize: 14 }} />
                    <span>Clear all chats</span>
                  </button>
                </PopoverTrigger>
                <PopoverSurface style={{ maxWidth: 300, padding: 16 }}>
                  <div style={{ fontSize: 13, fontWeight: 600, marginBottom: 8 }}>Clear all chats?</div>
                  <div style={{ fontSize: 13, color: '#555', lineHeight: 1.5, marginBottom: 16 }}>
                    This action cannot be undone.
                  </div>
                  <div style={{ display: 'flex', gap: 8, justifyContent: 'flex-end' }}>
                    <Button size="small" onClick={() => setClearAllOpen(false)}>Cancel</Button>
                    <Button size="small" appearance="primary" style={{ background: '#d32f2f' }} onClick={handleClearAll}>Delete all</Button>
                  </div>
                </PopoverSurface>
              </Popover>
            </div>
          </div>
        </>
      )}

      {/* ── Settings Drawer ── */}
      {settingsOpen && (
        <SettingsDrawer
          open={settingsOpen}
          settings={aiSettings}
          providerCache={providerCache}
          onSave={(s) => {
            setAiSettings(s);
            saveSettings(s);
            setProviderCache(loadProviderCache());
            setSettingsOpen(false);
          }}
          onClose={() => setSettingsOpen(false)}
        />
      )}

      {/* ── Tools Drawer ── */}
      {toolsOpen && (
        <ToolsDrawer
          open={toolsOpen}
          mcpServers={mcpServers}
          onClose={() => setToolsOpen(false)}
          onAddServer={addServer}
          onRemoveServer={(id) => removeServer(id)}
          onActivateServer={(id) => activateServer(id)}
          onTestServer={testServer}
        />
      )}
      </div>
    </div>
  );
};
