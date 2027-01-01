import { brandIcons } from "../lib/brand";
import "./LuxLogo.css";

type LuxLogoProps = {
  className?: string;
  alt?: string;
};

export function LuxLogo({ className = "", alt = "" }: LuxLogoProps) {
  return (
    <span className={`lux-theme-logo ${className}`.trim()}>
      <img className="lux-theme-logo-image lux-theme-logo-light" src={brandIcons.light} alt={alt} />
      <img className="lux-theme-logo-image lux-theme-logo-dark" src={brandIcons.dark} alt={alt} />
    </span>
  );
}
