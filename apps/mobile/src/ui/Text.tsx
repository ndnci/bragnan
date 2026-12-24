/**
 * The texts of the app, in Inter: every screen takes `Text` and `TextInput` from here, never from React
 * Native. A phone does not make a weight out of another: each has its own file, by its name.
 */
import { createContext, useContext, type Ref } from "react";
import {
  StyleSheet,
  Text as Plain,
  TextInput as PlainInput,
  type TextInputInstance,
  type TextInputProps,
  type TextProps,
  type TextStyle,
} from "react-native";
import { interOf } from "./fonts";

/** Inside another text, which already says the font. */
const Inside = createContext(false);

function inInter(style: TextProps["style"], inside: boolean): TextProps["style"] {
  const flat: TextStyle = StyleSheet.flatten(style) ?? {};
  // Code has a font of its own, and a text in a text that says no weight takes the one around it.
  if (flat.fontFamily || (inside && !flat.fontWeight)) return style;
  return [style, { fontFamily: interOf(flat.fontWeight), fontWeight: "normal" }];
}

export function Text({ style, ...rest }: TextProps) {
  const inside = useContext(Inside);
  return (
    <Inside.Provider value>
      <Plain {...rest} style={inInter(style, inside)} />
    </Inside.Provider>
  );
}

/** What a `ref` on it gives. */
export type TextInput = TextInputInstance;

export function TextInput({ style, ...rest }: TextInputProps & { ref?: Ref<TextInputInstance> }) {
  return <PlainInput {...rest} style={inInter(style, false)} />;
}
