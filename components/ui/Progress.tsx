export type ProgressProps = {
  label?: string;
  value?: string;
  percent?: number;
  className?: string;
};

export default function Progress({
  label = "Stage progress",
  value,
  percent = 64,
  className = "",
}: ProgressProps) {
  const clamped = Math.max(0, Math.min(100, percent));
  const displayValue = value ?? `${Math.round(clamped)}%`;

  return (
    <div className={`h-progress${className ? ` ${className}` : ""}`}>
      <div className="h-progress__head">
        <span className="h-progress__label">{label}</span>
        <span className="h-progress__value">{displayValue}</span>
      </div>
      <progress
        className="h-progress__native"
        aria-label={label}
        max={100}
        value={clamped}
      />
    </div>
  );
}
