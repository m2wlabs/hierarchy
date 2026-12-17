"use client";

import { useState } from "react";
import Alert from "@/components/ui/Alert";
import Attachment from "@/components/ui/Attachment";
import Button from "@/components/ui/Button";
import ChatComposer from "@/components/ui/ChatComposer";
import ChatMessage from "@/components/ui/ChatMessage";
import IconButton from "@/components/ui/IconButton";
import { SidebarSimpleGlyph } from "@/components/ui/Icon";
import ScrollArea from "@/components/ui/ScrollArea";
import TypingIndicator from "@/components/ui/TypingIndicator";
import LeftSidebar from "@/components/shell/LeftSidebar";
import Titlebar from "@/components/shell/Titlebar";
import InnerSidebar from "./InnerSidebar";

export default function GroupChatPage() {
  const [leftOpen, setLeftOpen] = useState(true);
  const [innerOpen, setInnerOpen] = useState(true);

  return (
    <div className="app-screen">
      <Titlebar
        leftOpen={leftOpen}
        rightOpen={innerOpen}
        onToggleLeft={() => setLeftOpen((open) => !open)}
        onToggleRight={() => setInnerOpen((open) => !open)}
        leftLabel="Toggle left sidebar"
        rightLabel="Toggle chat navigation"
        stagePhase={{ stage: "S0,", phase: "Ph1.3" }}
      />
      <div className="app-body">
        <div className="sidebar-slot sidebar-slot--left" data-open={leftOpen}>
          <LeftSidebar activePage="group-chat" />
        </div>

        <main className="chat-main">
          <div className="chat-head">
            <div className="chat-head__left">
              <button
                type="button"
                className="chat-toggle"
                aria-label="Toggle left inner sidebar"
                title="Toggle left inner sidebar"
                aria-pressed={innerOpen}
                onClick={() => setInnerOpen((open) => !open)}
              >
                <SidebarSimpleGlyph filled={innerOpen} size={20} />
              </button>
              <h1 className="chat-head__title">Casual Greeting</h1>
            </div>
            <div className="chat-head__actions">
              <IconButton icon="search" label="Search in chat" size={30} iconSize={16} />
              <IconButton icon="bell" label="Notifications" size={30} iconSize={16} />
              <Button tone="secondary" size="sm">
                Pause agents
              </Button>
              <button
                type="button"
                className="chat-toggle chat-toggle--flipped"
                aria-label="Toggle chat navigation"
                title="Toggle chat navigation"
                aria-pressed={innerOpen}
                onClick={() => setInnerOpen((open) => !open)}
              >
                <SidebarSimpleGlyph filled={innerOpen} size={20} />
              </button>
            </div>
          </div>

          <div className="chat-split">
            <div className="sidebar-slot sidebar-slot--inner" data-open={innerOpen}>
              <InnerSidebar />
            </div>

            <section className="chat-thread-col" aria-label="Conversation">
              <ScrollArea className="chat-thread-scroll">
                <div className="chat-thread">
                  <div className="chat-day" role="separator" aria-label="Today, Stage 2">
                    <span className="chat-day__line" />
                    <span className="chat-day__label">Today · Stage 2</span>
                    <span className="chat-day__line" />
                  </div>

                  <ChatMessage role="leader" />
                  <div className="chat-attachment-row">
                    <span className="chat-attachment-row__indent" aria-hidden="true" />
                    <Attachment
                      name="evidence-142.png"
                      meta="PNG · 1.2 MB · checksum 9f2a"
                      tag="verified"
                    />
                  </div>

                  <ChatMessage role="reviewer" />
                  <ChatMessage role="human" />
                  <ChatMessage role="worker" />
                  <div className="chat-attachment-row">
                    <span className="chat-attachment-row__indent" aria-hidden="true" />
                    <Attachment
                      name="lease-test.log"
                      meta="LOG · 38 KB · 14 passed, 0 failed"
                      tag="raw"
                    />
                  </div>

                  <ChatMessage role="leader" time="09:47">
                    Good. T-142 is back in review and the cost guard is at 62% - no pause needed.
                  </ChatMessage>

                  <Alert
                    tone="warning"
                    title="Hook fired · T-131 blocked"
                    text="Hardcoded secret found in config.ts. The task stays in progress until it is removed."
                  />

                  <TypingIndicator />
                  <div className="chat-thread__spacer" aria-hidden="true" />
                </div>
              </ScrollArea>
              <div className="chat-composer-dock">
                <ChatComposer />
              </div>
            </section>
          </div>
        </main>
      </div>
    </div>
  );
}
