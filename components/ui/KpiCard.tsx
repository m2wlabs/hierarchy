export type KpiCardProps = {
  label?: string;
  value?: string;
  delta?: string;
  foot?: string;
  className?: string;
};

export default function KpiCard({
  label = "Open tasks",
  value = "18",
  delta = "+3",
  foot = "of 47 planned",
  className = "",
}: KpiCardProps) {
  return (
    <div className={`h-kpi${className ? ` ${className}` : ""}`}>
      <div className="h-kpi__top">
        <span className="h-kpi__label">{label}</span>
        <span className="h-kpi__delta">{delta}</span>
      </div>
      <p className="h-kpi__value">{value}</p>
      <span className="h-kpi__foot">{foot}</span>
    </div>
  );
}
