import { useEffect, useRef, useState, type FormEvent } from "react";
import { MessageSquare, Send, X } from "lucide-react";
import { weftClient } from "../api/weftClient";
import type { DocumentId } from "../types/ipc";
import { appendChatMessage, chatsOf, roomOf, useLive } from "./liveStore";

export interface LiveChatWidgetProps {
  docId: DocumentId | null;
}

/**
 * Floating, collapsible chat widget in the bottom-right corner of the editor
 * when the current document is in a live session.
 */
export function LiveChatWidget({ docId }: LiveChatWidgetProps) {
  const room = useLive((s) => roomOf(s, docId));
  const messages = useLive((s) => chatsOf(s, docId));
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState("");
  const [seenCount, setSeenCount] = useState(0);
  const listRef = useRef<HTMLDivElement | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    if (open) {
      setSeenCount(messages.length);
      if (listRef.current) {
        listRef.current.scrollTop = listRef.current.scrollHeight;
      }
    }
  }, [open, messages.length]);

  useEffect(() => {
    setOpen(false);
    setDraft("");
    setSeenCount(0);
  }, [docId]);

  if (!docId || !room) return null;

  const unread = open ? 0 : Math.max(0, messages.length - seenCount);

  async function handleSubmit(event: FormEvent) {
    event.preventDefault();
    if (!docId) return;
    const text = draft.trim();
    if (!text) return;

    const id =
      typeof crypto !== "undefined" && typeof crypto.randomUUID === "function"
        ? crypto.randomUUID()
        : `${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
    const sentAtMs = Date.now();

    setDraft("");
    appendChatMessage({
      id,
      docId,
      peerId: "self",
      name: "You",
      actorHex: "",
      text,
      sentAtMs,
      isOwn: true,
    });
    await weftClient.liveSendChat(docId, id, text, sentAtMs);
  }

  return (
    <div className="live-chat-widget" data-open={open ? "true" : "false"}>
      {open ? (
        <section
          className="live-chat-panel"
          aria-label="Live chat"
        >
          <header className="live-chat-header">
            <span className="live-chat-title">
              <MessageSquare size={14} aria-hidden="true" />
              <span>Live chat</span>
            </span>
            <button
              type="button"
              className="btn-icon btn-icon--sm"
              aria-label="Close live chat"
              onClick={() => setOpen(false)}
            >
              <X size={14} aria-hidden="true" />
            </button>
          </header>

          <div ref={listRef} className="live-chat-messages" role="log" aria-live="polite">
            {messages.length === 0 ? (
              <p className="live-chat-empty">
                No messages yet. Say hello to peers in this live room.
              </p>
            ) : (
              messages.map((msg) => (
                <div
                  key={msg.id}
                  className="live-chat-msg"
                  data-own={msg.isOwn ? "true" : undefined}
                >
                  <div className="live-chat-msg-meta">
                    <span className="live-chat-msg-author">{msg.name}</span>
                    <span className="live-chat-msg-time">
                      {new Date(msg.sentAtMs).toLocaleTimeString([], {
                        hour: "2-digit",
                        minute: "2-digit",
                      })}
                    </span>
                  </div>
                  <p className="live-chat-msg-text">{msg.text}</p>
                </div>
              ))
            )}
          </div>

          <form className="live-chat-form" onSubmit={(e) => void handleSubmit(e)}>
            <input
              ref={inputRef}
              type="text"
              className="field-input field-input--compact live-chat-input"
              placeholder="Message room…"
              aria-label="Chat message"
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
            />
            <button
              type="submit"
              className="btn btn-primary btn-sm live-chat-send"
              aria-label="Send message"
              disabled={!draft.trim()}
            >
              <Send size={13} aria-hidden="true" />
            </button>
          </form>
        </section>
      ) : (
        <button
          type="button"
          className="live-chat-fab"
          aria-label={unread > 0 ? `Open live chat (${unread} unread)` : "Open live chat"}
          onClick={() => {
            setOpen(true);
            window.setTimeout(() => inputRef.current?.focus(), 0);
          }}
        >
          <MessageSquare size={16} aria-hidden="true" />
          <span>Chat</span>
          {unread > 0 && <span className="live-chat-badge">{unread}</span>}
        </button>
      )}
    </div>
  );
}
