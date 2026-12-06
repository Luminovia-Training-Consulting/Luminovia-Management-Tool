/** A keyboard-operable course exam disclosure that retains in-progress forms. */
import { useId, useState, type ReactNode } from "react";
import { ChevronDown } from "lucide-react";

export function CourseExamCard({
  title,
  description,
  initiallyOpen = false,
  children,
}: {
  title: string;
  description: string;
  initiallyOpen?: boolean;
  children: ReactNode;
}) {
  const content = useId();
  const [disclosure, setDisclosure] = useState<"unopened" | "open" | "closed">(
    initiallyOpen ? "open" : "unopened",
  );
  const open =
    disclosure === "open" || (disclosure === "unopened" && initiallyOpen);

  return (
    <div className="panel learning-panel course-exam-card">
      <button
        className="course-exam-card-trigger"
        type="button"
        aria-expanded={open}
        aria-controls={content}
        onClick={() => setDisclosure(open ? "closed" : "open")}
      >
        <span>
          <span>{title}</span>
          <span className="muted">{description}</span>
        </span>
        <ChevronDown size={20} aria-hidden="true" />
      </button>
      <div id={content} hidden={!open} className="course-exam-card-content">
        {(open || disclosure === "closed") && children}
      </div>
    </div>
  );
}
