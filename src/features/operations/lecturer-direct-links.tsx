/** Direct message and profile/CV links for confirmed assigned lecturers on company course views. */
import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { Button } from "../../components/ui/button";

export function LecturerDirectLinks({ lecturerId }: { lecturerId: string }) {
  const { i18n } = useTranslation();
  const de = i18n.language.startsWith("de");
  return (
    <span className="course-lecturer-links">
      <Button asChild size="sm" variant="secondary">
        <Link to={`/chats?contact=${encodeURIComponent(lecturerId)}`}>
          {de ? "Dozent:in anschreiben" : "Message lecturer"}
        </Link>
      </Button>
      <Button asChild size="sm" variant="ghost">
        <Link to={`/people/${encodeURIComponent(lecturerId)}`}>
          {de ? "Profil & Lebenslauf" : "Profile & CV"}
        </Link>
      </Button>
    </span>
  );
}
