"use client";

import { Notifications } from "@mantine/notifications";
import { ConfirmHost } from "./Confirm";

/** Where notices and questions are drawn: inside the language shown, and able to ask the server. */
export function Hosts() {
  return (
    <>
      <Notifications position="bottom-right" containerWidth={360} zIndex={1000} />
      <ConfirmHost />
    </>
  );
}
