/** The development twin of `jsx-runtime.ts`: React's warnings keep their file and line. */
import { Fragment, jsxDEV as reactJsxDEV } from "react/jsx-dev-runtime";
import { localize } from "./jsx-runtime";

export { Fragment };
export const jsxDEV: typeof reactJsxDEV = (type, props, ...rest) =>
  reactJsxDEV(type, localize(props as Record<string, unknown>), ...rest);
