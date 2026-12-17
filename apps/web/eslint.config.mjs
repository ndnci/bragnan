import next from "eslint-config-next";

const config = [
  ...next,
  {
    files: ["src/**/*.{ts,tsx}"],
    ignores: ["src/lib/time.ts"],
    rules: {
      "no-restricted-syntax": [
        "error",
        {
          selector: "CallExpression[callee.property.name='relativeTime']",
          message: "Use useRelativeTime() (@/lib/time): relative times need a `now` that moves.",
        },
      ],
    },
  },
  { ignores: [".next/**", "node_modules/**", "next-env.d.ts"] },
];

export default config;
