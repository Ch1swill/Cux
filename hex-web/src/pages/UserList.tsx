import { useCallback, useMemo } from "react"
import { UserGroupsSection } from "@/pages/emby/UserGroupsSection"
import type { UserGroup } from "@/pages/emby/userListViewUtils"
import { useToast } from "@/lib/toast"
import { queryKeys, useApiQuery } from "@/lib/query"
import { getErrorMessage } from "@/lib/config"
import { normalizeAdminUsers, type EmbyUser } from "./userListData"

export default function UserGroupsPage() {
  const embyUsersQuery = useApiQuery<{ data?: EmbyUser[] }>("/api/users/emby", {
    key: queryKeys.users.emby(),
  })
  const groupsQuery = useApiQuery<{ data?: UserGroup[] }>("/api/users/emby/groups", {
    key: queryKeys.users.groups(),
  })

  const embyUsers = useMemo(
    () => (embyUsersQuery.data?.data || []).filter(user => user.emby_user_id?.trim()),
    [embyUsersQuery.data]
  )
  const groups = useMemo(() => groupsQuery.data?.data || [], [groupsQuery.data])
  const { toast } = useToast()
  const show = useCallback((variant: "success" | "error", text: string) => toast({ variant, text }), [toast])

  const allUsers = useMemo(() => normalizeAdminUsers(embyUsers), [embyUsers])
  const mutate = useCallback(
    async (_key: string, action: () => Promise<void>, success: string) => {
      try {
        await action()
        show("success", success)
      } catch (error) {
        show("error", getErrorMessage(error))
      }
    },
    [show]
  )

  if (embyUsersQuery.isError || groupsQuery.isError) return <p role="alert">用户组加载失败</p>
  if (embyUsersQuery.isPending || groupsQuery.isPending) return <p>正在加载用户组…</p>
  return <UserGroupsSection groups={groups} allUsers={allUsers} onMutate={mutate} />
}
