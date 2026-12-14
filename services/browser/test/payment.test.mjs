// @ts-check
import { describe, expect, it } from "vitest";
import { bankCheck, checkPay, hideCardValues, showsAmount, showsCurrency } from "../src/rules.mjs";

describe("payments (ADR-0054)", () => {
  it("finds an amount however the page writes it", () => {
    const page = "Subtotal 1 234,50 € · Shipping 4,99 € · Total: €1,239.49 · 3 items · 50 EUR off";
    expect(showsAmount(page, 123450)).toBe(true);
    expect(showsAmount(page, 499)).toBe(true);
    expect(showsAmount(page, 123949)).toBe(true);
    expect(showsAmount(page, 5000)).toBe(true); // "50" is 50.00
    expect(showsAmount(page, 300)).toBe(true); // "3 items": a number shown is a number shown
    expect(showsAmount(page, 1239)).toBe(false); // 12.39 is nowhere
    expect(showsAmount(page, 49)).toBe(false);
    expect(showsAmount("Total 1.234,50", 123450)).toBe(true);
    expect(showsAmount("Total 1'234.50", 123450)).toBe(true);
    expect(showsAmount("Total 1 234,50", 123450)).toBe(true);
    expect(showsAmount("Pay $12", 1200)).toBe(true);
    expect(showsAmount("Pay $12.00", 1200)).toBe(true);
    expect(showsAmount("Pay $112.00", 1200)).toBe(false);
  });

  it("finds a currency by its code or its symbol", () => {
    expect(showsCurrency("Total 12,00 €", "EUR")).toBe(true);
    expect(showsCurrency("Total 12.00 EUR", "EUR")).toBe(true);
    expect(showsCurrency("Total $12.00", "USD")).toBe(true);
    expect(showsCurrency("Total £12.00", "GBP")).toBe(true);
    expect(showsCurrency("Total 12.00", "EUR")).toBe(false);
    expect(showsCurrency("EUROPE 12.00", "EUR")).toBe(false);
  });

  it("recognizes a bank's confirmation by its frames or its words", () => {
    expect(bankCheck({ text: "Checkout. Payments are protected.", frames: [] })).toBe(false);
    expect(bankCheck({ text: "", frames: [{ url: "https://acs.bank.test/3ds2/challenge", name: "" }] })).toBe(
      true,
    );
    expect(
      bankCheck({ text: "", frames: [{ url: "https://js.stripe.test/v3/three-ds-2-challenge", name: "" }] }),
    ).toBe(true);
    expect(bankCheck({ text: "", frames: [{ url: "https://pay.test/", name: "threeDSecureIframe" }] })).toBe(
      true,
    );
    expect(bankCheck({ text: "Confirm this payment in your banking app", frames: [] })).toBe(true);
    expect(bankCheck({ text: "Verified by Visa: enter the code we sent", frames: [] })).toBe(true);
    expect(bankCheck({ text: "Mastercard Identity Check", frames: [] })).toBe(true);
    expect(bankCheck({ text: "3-D Secure authentication", frames: [] })).toBe(true);
  });

  it("hides the card values it filled and any card number a page shows", () => {
    const filled = ["4111111111111111", "123", "01/30", "Ada Lovelace"];
    const aria = [
      '- textbox "Card number": "4111 1111 1111 1111"',
      '- textbox "CVC": "123"',
      '- textbox "Expiry": 01/30',
      '- textbox "Name on card": Ada Lovelace',
      "- text: Order 123 for Ada Lovelace",
      "- text: 5555-5555-5555-4444 is on file",
    ].join("\n");
    const out = hideCardValues(aria, filled);
    expect(out).not.toMatch(/4111|5555|01\/30|Lovelace/);
    expect(out).toContain('textbox "CVC": "[hidden]"');
    // A short value is hidden in fields only, not in the rest of the page.
    expect(out).toContain("Order 123 for");
  });

  it("checks what a payment says before clicking", () => {
    const ok = checkPay({ host: "shop.test", amount: 4999, currency: "EUR", role: "button", name: "Pay" });
    expect(ok).toMatchObject({ host: "shop.test", amount: 4999, currency: "EUR" });
    expect(ok.target).toMatchObject({ role: "button", name: "Pay" });
    expect(() => checkPay({ host: "shop.test", amount: 0, currency: "EUR", role: "button" })).toThrow(
      /amount/,
    );
    expect(() => checkPay({ host: "shop.test", amount: 10, currency: "eur", role: "button" })).toThrow(
      /currency/,
    );
    expect(() => checkPay({ amount: 10, currency: "EUR", role: "button" })).toThrow(/site/);
    expect(() => checkPay({ host: "shop.test", amount: 10, currency: "EUR" })).toThrow();
  });
});
