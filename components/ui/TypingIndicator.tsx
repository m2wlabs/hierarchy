export type TypingIndicatorProps = {
  label?: string;
  className?: string;
};

export default function TypingIndicator({
  label = "Sonnet is reviewing…",
  className = "",
}: TypingIndicatorProps) {
  return (
    <div className={`h-typing${className ? ` ${className}` : ""}`} role="status">
      <span className="h-typing__dots" aria-hidden="true">
        <span className="h-typing__dot" />
        <span className="h-typing__dot" />
        <span className="h-typing__dot" />
      </span>
      <span className="h-typing__label">{label}</span>
    </div>
  );
}
