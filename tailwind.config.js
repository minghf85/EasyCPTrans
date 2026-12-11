/** @type {import('tailwindcss').Config} */

/**
 * Palette shades resolve through CSS variables defined in `index.css`, which
 * swap under `prefers-color-scheme: dark`. Components keep writing normal
 * utilities (`text-gray-700`, `bg-surface`) and the window follows the Windows
 * light/dark setting without per-class dark variants.
 */
const scale = (name, shades) =>
  Object.fromEntries(
    shades.map((shade) => [shade, `rgb(var(--${name}-${shade}) / <alpha-value>)`]),
  );

const SHADES = [50, 100, 200, 300, 400, 500, 600, 700, 800, 900, 950];

export default {
  content: [
    "./index.html",
    "./src/**/*.{js,ts,jsx,tsx}",
  ],
  theme: {
    extend: {
      colors: {
        // Theme-aware "white": the card/input/panel surface.
        surface: "rgb(var(--surface) / <alpha-value>)",
        // Filled primary actions. Separate from the blue text scale because a
        // fill must stay saturated in dark mode while blue text must lighten.
        brand: {
          DEFAULT: "rgb(var(--brand) / <alpha-value>)",
          hover: "rgb(var(--brand-hover) / <alpha-value>)",
        },
        gray: scale("gray", SHADES),
        slate: scale("slate", SHADES),
        blue: scale("blue", SHADES),
        amber: scale("amber", SHADES),
        red: scale("red", SHADES),
        green: scale("green", SHADES),
        purple: scale("purple", SHADES),
      },
      // Named so the var() values resolve as box-shadow, not as a shadow
      // color — `shadow-[var(--x)]` is parsed as `--tw-shadow-color`.
      boxShadow: {
        card: "var(--shadow-card)",
        "card-hover": "var(--shadow-card-hover)",
        "card-selected": "var(--shadow-card-selected)",
        menu: "var(--shadow-menu)",
        modal: "var(--shadow-modal)",
      },
    },
  },
  plugins: [],
}
