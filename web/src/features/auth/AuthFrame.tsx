import type { ReactNode } from "react";
import { brandIcons } from "../../lib/brand";

type AuthFrameProps = {
  children: ReactNode;
  visual?: ReactNode;
  step?: 1 | 2;
};

export function AuthFrame({ children, visual, step }: AuthFrameProps) {
  return (
    <main className="cux-entry">
      <div className="cux-entry-frame">
        <div className="cux-entry-scene">
          {visual ?? <img className="cux-entry-lake" src="/cux-lake.svg" alt="" />}
          <div className="cux-entry-brand">
            <img src={brandIcons.dark} alt="" width="36" height="36" />
            Cux
          </div>
        </div>
        <div className="cux-entry-panel">
          {step && (
            <div className="cux-entry-steps">
              <span>初始设置</span>
              <span aria-label={`第 ${step} 步，共 2 步`}>{step} / 2</span>
              <div className="cux-entry-track" aria-hidden="true"><i style={{ width: `${step * 50}%` }} /></div>
            </div>
          )}
          {children}
        </div>
      </div>
    </main>
  );
}
