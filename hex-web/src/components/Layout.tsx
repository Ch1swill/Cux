import { useEffect } from "react"
import { NavLink, Outlet, useNavigate } from "react-router-dom"
import { startServerEvents, stopServerEvents } from "@/lib/sse"
import { clearToken, isEmbeddedBase, logoutEmbeddedLux } from "@/lib/utils"

const pages = [["/", "主页"], ["/emby", "播放"], ["/groups", "用户组"], ["/logs", "日志"]]

export default function Layout() {
  const navigate = useNavigate()
  useEffect(() => {
    startServerEvents()
    return () => stopServerEvents()
  }, [])
  function logout() {
    if (isEmbeddedBase()) return void logoutEmbeddedLux()
    clearToken()
    navigate("/login", { replace: true })
  }
  return (
    <div className="relative flex h-dvh overflow-hidden flex-col bg-background text-foreground">
      <main className="flex-1 overflow-y-auto px-4 pt-6 pb-28 md:px-10">
        <div className="mx-auto max-w-7xl"><Outlet /></div>
      </main>
      <nav className="absolute left-8 right-8 bottom-5 mx-auto flex max-w-lg items-center justify-around rounded-2xl border bg-card p-3 shadow-lg">
        {pages.map(([to, label]) => (
          <NavLink key={to} to={to} end className={({isActive}) => isActive ? "font-bold text-primary" : "text-muted-foreground"}>
            {label}
          </NavLink>
        ))}
        <button type="button" onClick={logout}>退出</button>
      </nav>
    </div>
  )
}
