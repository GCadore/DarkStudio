/** @type {import('tailwindcss').Config} */
export default {
  content: ['./index.html', './src/**/*.{ts,tsx}'],
  theme: {
    extend: {
      colors: {
        studio: {
          canvas: '#060706',
          panel: '#0f110f',
          surface: '#151815',
          elevated: '#1b1f1b',
          hover: '#222721',
          border: '#232822',
          'border-strong': '#30382e',
          text: '#f3f5f2',
          muted: '#939d90',
          subtle: '#656e63',
        },
        limecore: {
          DEFAULT: '#a3e635',
          bright: '#b6f53d',
          dim: '#84cc16',
          bubble: '#253516',
          'bubble-border': '#405b24',
        },
      },
      fontFamily: {
        sans: ['"Manrope"', 'system-ui', '-apple-system', 'sans-serif'],
        mono: [
          '"JetBrains Mono"',
          'ui-monospace',
          'SFMono-Regular',
          'Menlo',
          'Monaco',
          'Consolas',
          'monospace',
        ],
      },
      borderRadius: {
        shell: '22px',
        card: '14px',
      },
      boxShadow: {
        lime: '0 8px 24px -6px rgba(163, 230, 53, 0.35)',
        panel: '0 16px 40px -18px rgba(0, 0, 0, 0.75)',
      },
    },
  },
  plugins: [],
};
