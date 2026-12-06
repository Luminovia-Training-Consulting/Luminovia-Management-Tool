import "./progress-ring.css";

export function ProgressRing({
  value,
  label,
  valueText,
  className,
}: {
  value: number;
  label: string;
  valueText?: string;
  className?: string;
}) {
  return (
    <div
      className={className ? `progress-ring ${className}` : "progress-ring"}
      role="progressbar"
      aria-label={label}
      aria-valuenow={value}
      aria-valuetext={valueText}
    >
      <svg viewBox="0 0 44 44" aria-hidden="true">
        <circle cx="22" cy="22" r="18" />
        <circle
          cx="22"
          cy="22"
          r="18"
          pathLength="100"
          strokeDasharray={`${value} 100`}
        />
      </svg>
      <strong>{value}%</strong>
    </div>
  );
}
