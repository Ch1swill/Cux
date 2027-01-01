import { Link, useNavigate } from "react-router-dom";
import type { ReactNode } from "react";
import { AdminPageHeading } from "../../../components/layout/AdminPageHeading";

export type UsersViewKey = "users" | "groups" | "deleted";

export type PolicySectionKey = "defaults" | "presets" | "blocklist" | "retention" | "proxy";

const VIEW_TABS: Array<{ key: UsersViewKey; label: string; href: string }> = [
  { key: "users", label: "用户", href: "/admin/users" },
  { key: "groups", label: "用户组", href: "/admin/users?view=groups" },
  { key: "deleted", label: "回收站", href: "/admin/users?view=deleted" },
];

const POLICY_TABS: Array<{ key: string; label: string; sections: PolicySectionKey[]; href: string }> = [
  { key: "defaults", label: "角色与权限", sections: ["defaults", "presets"], href: "/admin/users/settings?section=defaults" },
  { key: "security", label: "安全与保留", sections: ["blocklist", "proxy", "retention"], href: "/admin/users/settings?section=blocklist" },
];

type UsersWorkspaceProps = {
  activeView?: UsersViewKey;
  activeSection?: PolicySectionKey;
  /** 标题行右侧的主操作。 */
  actions?: ReactNode;
  children: ReactNode;
};

export function UsersWorkspace({ activeView, activeSection, actions, children }: UsersWorkspaceProps) {
  const navigate = useNavigate();
  const inPolicy = activeSection !== undefined;
  const subtitle = inPolicy
    ? "配置角色预设、访问安全与数据保留策略。"
    : "统一管理账户、用户组与访问策略。";

  return (
    <div className="lux-users-shell">
      <AdminPageHeading
        title="用户与权限"
        description={subtitle}
        actions={actions ? <div className="lux-users-heading-actions">{actions}</div> : null}
      />
      <div className="lux-users-nav-stack">
        <nav className="lux-users-tabs" aria-label="用户与权限分区">
          {VIEW_TABS.map(({ key, label, href }) => (
            <button
              key={key}
              type="button"
              aria-current={!inPolicy && activeView === key ? "page" : undefined}
              onClick={() => navigate(href)}
            >
              {label}
            </button>
          ))}
          <span className="lux-users-tabs-divider" aria-hidden="true" />
          <Link
            className="lux-users-tabs-policy"
            to="/admin/users/settings"
            aria-current={inPolicy ? "page" : undefined}
          >
            策略与安全
          </Link>
        </nav>
        {inPolicy ? (
          <nav className="lux-users-subnav" aria-label="策略分组">
            {POLICY_TABS.map(({ key, label, sections, href }) => (
              <button
                key={key}
                type="button"
                aria-pressed={sections.includes(activeSection)}
                onClick={() => navigate(href)}
              >
                {label}
              </button>
            ))}
          </nav>
        ) : null}
      </div>
      <div className="lux-users-pane">{children}</div>
    </div>
  );
}
