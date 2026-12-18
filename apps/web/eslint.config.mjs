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
      // Questions are asked in Bragnan's own window: confirmAction() (@/components/Confirm).
      "no-restricted-globals": [
        "error",
        { name: "confirm", message: "Use confirmAction() from @/components/Confirm." },
        { name: "alert", message: "Use a notification (useNotify) or confirmAction()." },
        { name: "prompt", message: "Use a form in a FormModal." },
      ],
      "no-restricted-properties": [
        "error",
        ...["window", "globalThis", "self"].flatMap((object) => [
          { object, property: "confirm", message: "Use confirmAction() from @/components/Confirm." },
          { object, property: "alert", message: "Use a notification (useNotify) or confirmAction()." },
          { object, property: "prompt", message: "Use a form in a FormModal." },
        ]),
      ],
    },
  },
  { ignores: [".next/**", "node_modules/**", "next-env.d.ts"] },
];

export default config;
