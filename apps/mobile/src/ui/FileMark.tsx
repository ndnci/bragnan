/** The mark of a file, by what it is, as on the web. */
import { Icon, type IconName } from "./icons";
import { useTheme } from "./theme";

function markOf(mime: string): IconName {
  if (mime.startsWith("image/")) return "photo";
  if (mime.startsWith("video/")) return "movie";
  if (mime.startsWith("audio/")) return "music";
  if (mime === "application/pdf") return "pdf";
  if (mime.endsWith("wordprocessingml.document")) return "doc";
  if (mime.endsWith("spreadsheetml.sheet")) return "sheet";
  if (mime.endsWith("presentationml.presentation")) return "slides";
  if (mime.startsWith("text/")) return "textFile";
  if (/zip|compressed|tar/.test(mime)) return "zip";
  return "file";
}

export function FileMark({ mime }: { mime: string }) {
  return <Icon name={markOf(mime)} color={useTheme().accent} />;
}
