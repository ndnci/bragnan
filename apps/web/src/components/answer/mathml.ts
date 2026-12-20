/**
 * What draws formulas, loaded with the first one: TeX to MathML, its style sheet, and a font with
 * the sizes and places mathematics need. Most computers have none, and a fraction drawn without
 * one is crushed; it comes from this app, like everything else a page loads.
 */
import "temml/dist/Temml-Local.css";
import "@fontsource/stix-two-math/latin-400.css";
import "./mathml.css";

export { default } from "temml";
