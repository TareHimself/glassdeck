import type { DOMAttributes, ReactElement } from "react";

/** React Aria types a trigger as a plain DOM element; our buttons pass every prop and their ref through to one, so they work too. */
export const asTrigger = (element: ReactElement) => element as ReactElement<DOMAttributes<Element>, string>;
