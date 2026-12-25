import { createContext } from "react";

/** The answer is read by someone without an account (ADR-0158): nothing in it asks the account for anything. */
export const Outside = createContext(false);
