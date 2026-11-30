/** The app's mark: a parrot in profile on its green tile. The colours are the
 *  brand's own and do not follow the theme. */
const CotorraMark = ({
  size = 32,
  className,
}: {
  size?: number | string;
  className?: string;
}) => (
  <svg
    width={size}
    height={size}
    className={className}
    viewBox="0 0 128 128"
    aria-hidden="true"
  >
    <defs>
      <linearGradient id="cotorra-tile" x1="0.2" y1="0" x2="0.8" y2="1">
        <stop offset="0" stopColor="#3ad193" />
        <stop offset="0.55" stopColor="#17a068" />
        <stop offset="1" stopColor="#0e7a4e" />
      </linearGradient>
      <clipPath id="cotorra-clip">
        <rect width="128" height="128" rx="29" />
      </clipPath>
    </defs>
    <g clipPath="url(#cotorra-clip)">
      <rect width="128" height="128" fill="url(#cotorra-tile)" />
      <g transform="translate(14 14)">
        <path
          d="M15 114V58C15 34 31 17 52 17c17 0 30 12 30 28 0 15-10 27-24 31v38z"
          fill="#f6fff9"
        />
        <path
          d="M70 34c14-1 24 9 23 22-1 6-4 11-8 14-1-9-7-16-17-18z"
          fill="#ffd23f"
        />
        <path d="M68 55c7 1 13 6 15 13-7 2-14-1-18-7z" fill="#f0b400" />
        <circle cx="56" cy="39" r="6.5" fill="#0b3d2a" />
        <circle cx="58" cy="37" r="2" fill="#fff" />
        <path
          d="M15 66c11-3 21 3 25 14M15 82c7-2 13 1 16 7"
          fill="none"
          stroke="#17a068"
          strokeWidth="5"
          strokeLinecap="round"
        />
      </g>
    </g>
  </svg>
);

export default CotorraMark;
