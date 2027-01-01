import type { ReactNode } from "react";

type AdminPageHeadingProps = {
  title: string;
  description: string;
  actions?: ReactNode;
};

export function AdminPageHeading({ title, description, actions }: AdminPageHeadingProps) {
  return (
    <header className="lux-admin-page-heading lux-console-heading">
      <div>
        <h1>{title}</h1>
        <p>{description}</p>
      </div>
      {actions}
    </header>
  );
}
