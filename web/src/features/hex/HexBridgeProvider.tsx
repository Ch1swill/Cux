import "./hex-theme.css";
import type { ReactNode } from "react";
import { ToastProvider } from "@/components/ui/toast";

export function HexBridgeProvider({ children }: { children: ReactNode }) {
  return <ToastProvider>{children}</ToastProvider>;
}
