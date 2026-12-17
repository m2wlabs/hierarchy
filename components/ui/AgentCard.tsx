export type AgentCardProps = {
  initials?: string;
  name?: string;
  model?: string;
  task?: string;
  live?: boolean;
  className?: string;
};

export default function AgentCard({
  initials = "OP",
  name = "Opus · Leader",
  model = "claude-opus-4 · verified",
  task = "Reviewing T-142 evidence",
  live = true,
  className = "",
}: AgentCardProps) {
  return (
    <div className={`h-agent-card${className ? ` ${className}` : ""}`}>
      <div className="h-agent-card__top">
        <span className="h-agent-card__avatar" aria-hidden="true">
          {initials}
        </span>
        <div className="h-agent-card__id">
          <span className="h-agent-card__name">{name}</span>
          <span className="h-agent-card__model">{model}</span>
        </div>
        {live ? (
          <span className="h-agent-card__live" aria-label="Live" title="Live" />
        ) : null}
      </div>
      <span className="h-agent-card__task">{task}</span>
    </div>
  );
}
