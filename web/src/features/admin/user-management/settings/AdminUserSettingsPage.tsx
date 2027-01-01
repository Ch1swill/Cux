import "../../user-management.css";
import { useSearchParams } from "react-router-dom";
import { AdminUserGlobalAccessRulesPanel } from "../../AdminUserGlobalAccessRulesPanel";
import { UsersWorkspace, type PolicySectionKey } from "../../users/UsersWorkspace";
import { AdminUserDefaultPermissionsSettings } from "./DefaultPermissionsSettings";
import { AdminUserPermissionPresetsSettings } from "./PermissionPresetsSettings";
import { AdminUserRetentionSettings } from "./RetentionSettings";
import { TrustedProxyPlaceholder } from "./TrustedProxyPlaceholder";

const policyGroups = [
  { id: "defaults", sections: ["defaults", "presets"] },
  { id: "security", sections: ["blocklist", "proxy", "retention"] },
] as const;

type PolicyGroupId = (typeof policyGroups)[number]["id"];

export function AdminUserSettingsPage() {
  const [searchParams] = useSearchParams();
  const requested = searchParams.get("section") ?? "defaults";
  const activeSection = (["defaults", "presets", "blocklist", "proxy", "retention"].includes(requested) ? requested : "defaults") as PolicySectionKey;
  const groupId: PolicyGroupId = policyGroups.find((group) => (group.sections as readonly string[]).includes(requested))?.id ?? "defaults";

  return (
    <div className="lux-admin-page lux-users-page">
      <UsersWorkspace activeSection={activeSection}>
        <div className="lux-users-policy-body">
          {groupId === "defaults" ? (
            <>
              <AdminUserPermissionPresetsSettings />
              <AdminUserDefaultPermissionsSettings />
            </>
          ) : (
            <>
              <AdminUserGlobalAccessRulesPanel />
              <TrustedProxyPlaceholder />
              <AdminUserRetentionSettings />
            </>
          )}
        </div>
      </UsersWorkspace>
    </div>
  );
}
