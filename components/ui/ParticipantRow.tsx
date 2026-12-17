export type ParticipantRowProps = {
  initials?: string;
  name?: string;
  role?: string;
  online?: boolean;
  className?: string;
};

export default function ParticipantRow({
  initials = "OP",
  name = "Opus",
  role = "Leader",
  online = true,
  className = "",
}: ParticipantRowProps) {
  return (
    <div className={`h-participant${className ? ` ${className}` : ""}`}>
      <span className="h-participant__avatar" aria-hidden="true">
        {initials}
      </span>
      <span className="h-participant__copy">
        <span className="h-participant__name">{name}</span>
        <span className="h-participant__role">{role}</span>
      </span>
      {online ? <span className="h-participant__dot" aria-label="Online" title="Online" /> : null}
    </div>
  );
}
