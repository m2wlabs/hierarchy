"use client";

import { useState } from "react";
import Button from "@/components/ui/Button";
import ChatComposer from "@/components/ui/ChatComposer";
import EmptyState from "@/components/ui/EmptyState";
import IconButton from "@/components/ui/IconButton";
import Select from "@/components/ui/Select";
import Tag from "@/components/ui/Tag";
import { TablerIcon } from "@/components/ui/Icon";
import { hub } from "@/lib/hub/client";
import { useHub, useHubQuery } from "@/lib/hub/react";

export default function SideQuestionPane({ selectedTaskId }: { selectedTaskId: string | null }) {
  const { available } = useHub();
  const agentsQuery = useHubQuery("agents", () => hub.agentList(), { enabled: available });
  const models = Array.from(new Set((agentsQuery.data ?? []).map((agent) => `${agent.provider} / ${agent.model}`)));
  const options = models.length ? models : ["No model connected"];
  const [model, setModel] = useState(options[0] ?? "No model connected");

  return (
    <section className="right-pane right-pane--side-question" aria-label="Side Question">
      <header className="right-pane__bar right-pane__bar--side-question">
        <div className="right-pane__bar-left">
          <TablerIcon name="message-plus" size={14} />
          <strong className="right-pane__bar-title">Side Question</strong>
          {selectedTaskId ? <Tag tone="neutral">{selectedTaskId.slice(0, 8)}</Tag> : null}
        </div>
        <div className="right-pane__bar-right">
          <Select size="sm" options={options} value={model} onChange={setModel} disabled={models.length === 0} className="right-pane__model-select" />
          <Button tone="secondary" size="compact" disabled>Promote</Button>
          <IconButton icon="trash" label="Clear side question" size={22} iconSize={13} />
        </div>
      </header>
      <div className="right-pane__scroll right-pane__scroll--side-question">
        <EmptyState icon="message-plus" title="No side questions yet" text="Side questions are unavailable until an AI provider is connected. The thread will appear here." />
      </div>
      <div className="right-pane__composer-dock">
        <ChatComposer placeholder="Side questions are unavailable until an AI provider is connected" disabled />
      </div>
    </section>
  );
}
