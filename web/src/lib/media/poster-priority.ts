import { createContext } from "react";

// Cards outside a virtual grid use the browser's native lazy loading.
export const PosterPriority = createContext<"native" | "defer" | "high" | "low">("native");
