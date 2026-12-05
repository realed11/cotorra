import { useId } from "react";

/** The app's mark: a parrot folded out of paper, head and shoulders, on its
 *  ivory tile. The colours are the brand's own and do not follow the theme.
 *  The drawing is the one in src-tauri/icons/src/app-icon.svg. */
const CotorraMark = ({
  size = 32,
  className,
}: {
  size?: number | string;
  className?: string;
}) => {
  // Each mark on the page needs its own ids. useId's colons are dropped: an
  // id made of letters and digits is safe in url(#…) everywhere.
  const id = `mark${useId().replace(/:/g, "")}`;
  return (
    <svg
      width={size}
      height={size}
      className={className}
      viewBox="0 0 1024 1024"
      aria-hidden="true"
    >
      <defs>
        <linearGradient id={`${id}-tile`} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#FFFCEF" />
          <stop offset="1" stopColor="#FBF3DA" />
        </linearGradient>
        <clipPath id={`${id}-clip`}>
          <rect width="1024" height="1024" rx="229" />
        </clipPath>
      </defs>
      <g clipPath={`url(#${id}-clip)`}>
        <rect width="1024" height="1024" fill={`url(#${id}-tile)`} />
        <polygon
          fill="#16885D"
          points="-221,1015 -23,750 -4,626 90,507 181,433 188,321 288,203 479,174 619,237 689,345 692,483 589,551 549,720 441,855 293,905 214,1070 -260,1070"
        />
        <polygon
          fill="#51BB67"
          points="-221,1015 -23,750 -4,626 90,507 181,433 332,489 398,572 -40,1068 -260,1070"
        />
        <polygon
          fill="#8FB5A1"
          points="181,433 188,321 288,203 479,174 619,237 689,345 692,483 579,556 398,572 332,489"
        />
        <polygon
          fill="#B7D2C0"
          points="188,321 288,203 479,174 619,237 689,345 437,422"
        />
        <polygon
          fill="#E57E45"
          points="689,345 796,366 865,440 874,516 823,597 775,629 778,547 734,511 688,541 639,510 608,441"
        />
        <polygon fill="#C4572B" points="874,516 823,597 775,629 778,547" />
        <circle cx="532" cy="338" r="53" fill="#123F34" />
        {/* A hairline, so the pale tile keeps its edge on a pale page. Half of
          it falls outside the clip. */}
        <rect
          width="1024"
          height="1024"
          rx="229"
          fill="none"
          stroke="#000"
          strokeOpacity="0.1"
          strokeWidth="2"
          vectorEffect="non-scaling-stroke"
        />
      </g>
    </svg>
  );
};

export default CotorraMark;
