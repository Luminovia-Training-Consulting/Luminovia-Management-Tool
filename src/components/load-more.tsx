import { useLoadOnIntersection } from "../lib/use-load-on-intersection";
import { LoaderCircle } from "lucide-react";
import { Button } from "./ui/button";

export function LoadMore({
  children,
  disabled = false,
  onLoad,
  pageKey,
  root,
}: {
  children: string;
  disabled?: boolean;
  onLoad: () => void;
  pageKey?: string | number;
  root?: Element | null;
}) {
  const sentinel = useLoadOnIntersection<HTMLDivElement>({
    enabled: !disabled,
    pageKey,
    onIntersect: onLoad,
    root,
  });
  return (
    <div ref={sentinel}>
      <Button
        type="button"
        variant="secondary"
        disabled={disabled}
        aria-busy={disabled}
        onClick={onLoad}
      >
        {disabled && (
          <LoaderCircle size={16} className="spin" aria-hidden="true" />
        )}
        {children}
      </Button>
    </div>
  );
}
