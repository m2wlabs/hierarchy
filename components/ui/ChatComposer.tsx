"use client";

import { useState, type FormEvent } from "react";
import { TablerIcon } from "./Icon";

export type ChatComposerProps = {
  placeholder?: string;
  defaultValue?: string;
  onSend?: (value: string) => void;
  className?: string;
};

export default function ChatComposer({
  placeholder = "Message the room or @mention an agent…",
  defaultValue = "",
  onSend,
  className = "",
}: ChatComposerProps) {
  const [value, setValue] = useState(defaultValue);

  const handleSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const message = value.trim();
    if (!message) return;
    onSend?.(message);
    setValue("");
  };

  return (
    <form className={`h-composer${className ? ` ${className}` : ""}`} onSubmit={handleSubmit}>
      <button type="button" className="h-composer__plus" aria-label="Add attachment" title="Add attachment">
        <TablerIcon name="plus" size={14} />
      </button>
      <div className="h-composer__field">
        <input
          className="h-composer__input"
          type="text"
          value={value}
          placeholder={placeholder}
          aria-label="Message"
          onChange={(event) => setValue(event.target.value)}
        />
      </div>
      <button type="submit" className="h-composer__send" aria-label="Send message" title="Send message">
        <TablerIcon name="send" size={14} />
      </button>
    </form>
  );
}
