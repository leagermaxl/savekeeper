/** A bar for work whose length nobody knows. */
export function BusyBar({ label }: { label: string }) {
  return (
    <div
      role="progressbar"
      aria-label={label}
      className="h-1.5 w-64 overflow-hidden rounded-control border border-control bg-surface"
    >
      {/* Without motion if Windows says so: `index.css`. */}
      <div className="h-full w-1/3 animate-pulse bg-accent forced-color-adjust-none" />
    </div>
  );
}
