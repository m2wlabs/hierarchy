"use client";

import { useState } from "react";
import DropdownItem from "./DropdownItem";

export type ChatMenuAction =
  | "rename"
  | "pin-chat"
  | "pin-project"
  | "toggle-unread"
  | "copy-title"
  | "copy-id"
  | "copy-transcript"
  | "fork"
  | "fork-clean"
  | "split-side-question"
  | "split-review"
  | "archive"
  | "delete";

export type ChatMenuProps = {
  pinned?: boolean;
  projectPinned?: boolean;
  unread?: boolean;
  onAction?: (action: ChatMenuAction) => void;
  className?: string;
};

type SubmenuKey = "copy" | "fork" | "split" | null;

export default function ChatMenu({
  pinned = false,
  projectPinned = false,
  unread = false,
  onAction,
  className = "",
}: ChatMenuProps) {
  const [openSubmenu, setOpenSubmenu] = useState<SubmenuKey>(null);

  return (
    <div
      className={`chat-menu${className ? ` ${className}` : ""}`}
      role="menu"
      aria-label="Conversation actions"
      onMouseLeave={() => setOpenSubmenu(null)}
    >
      <DropdownItem
        icon="pencil"
        label="Rename"
        onMouseEnter={() => setOpenSubmenu(null)}
        onClick={() => onAction?.("rename")}
      />
      <DropdownItem
        icon="pin"
        label={pinned ? "Unpin This Conversation" : "Pin This Conversation"}
        onMouseEnter={() => setOpenSubmenu(null)}
        onClick={() => onAction?.("pin-chat")}
      />
      <DropdownItem
        icon="pin"
        label={projectPinned ? "Unpin Entire Project" : "Pin Entire Project"}
        onMouseEnter={() => setOpenSubmenu(null)}
        onClick={() => onAction?.("pin-project")}
      />
      <DropdownItem
        icon="message"
        label={unread ? "Mark Read" : "Mark Unread"}
        onMouseEnter={() => setOpenSubmenu(null)}
        onClick={() => onAction?.("toggle-unread")}
      />

      <div className="chat-menu__sep" role="separator" />

      <div
        className="chat-menu__sub-anchor"
        onMouseEnter={() => setOpenSubmenu("copy")}
      >
        <DropdownItem
          icon="copy"
          label="Copy"
          hasSubmenu
          onClick={() => setOpenSubmenu((current) => (current === "copy" ? null : "copy"))}
        />
        {openSubmenu === "copy" ? (
          <div className="chat-menu__submenu" role="menu" aria-label="Copy options">
            <DropdownItem icon="copy" label="Copy Title" onClick={() => onAction?.("copy-title")} />
            <DropdownItem icon="file-text" label="Copy Transcript" onClick={() => onAction?.("copy-transcript")} />
            <DropdownItem icon="code" label="Copy Conversation ID" onClick={() => onAction?.("copy-id")} />
          </div>
        ) : null}
      </div>

      <div
        className="chat-menu__sub-anchor"
        onMouseEnter={() => setOpenSubmenu("fork")}
      >
        <DropdownItem
          icon="git-fork"
          label="Fork"
          hasSubmenu
          onClick={() => setOpenSubmenu((current) => (current === "fork" ? null : "fork"))}
        />
        {openSubmenu === "fork" ? (
          <div className="chat-menu__submenu" role="menu" aria-label="Fork options">
            <DropdownItem icon="git-fork" label="Fork Conversation" onClick={() => onAction?.("fork")} />
            <DropdownItem icon="plus" label="Fork Clean Thread" onClick={() => onAction?.("fork-clean")} />
          </div>
        ) : null}
      </div>

      <div
        className="chat-menu__sub-anchor"
        onMouseEnter={() => setOpenSubmenu("split")}
      >
        <DropdownItem
          icon="layout-columns"
          label="Split"
          hasSubmenu
          onClick={() => setOpenSubmenu((current) => (current === "split" ? null : "split"))}
        />
        {openSubmenu === "split" ? (
          <div className="chat-menu__submenu" role="menu" aria-label="Split view options">
            <DropdownItem
              icon="message-plus"
              label="Open in Side Question"
              onClick={() => onAction?.("split-side-question")}
            />
            <DropdownItem
              icon="files"
              label="Open Review Beside"
              onClick={() => onAction?.("split-review")}
            />
          </div>
        ) : null}
      </div>

      <div className="chat-menu__sep" role="separator" />

      <DropdownItem
        icon="archive"
        label="Archive"
        onMouseEnter={() => setOpenSubmenu(null)}
        onClick={() => onAction?.("archive")}
      />
      <DropdownItem
        icon="trash"
        label="Delete"
        iconTone="danger"
        onMouseEnter={() => setOpenSubmenu(null)}
        onClick={() => onAction?.("delete")}
      />
    </div>
  );
}
