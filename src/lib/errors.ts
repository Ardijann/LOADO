import type { AppError } from "./types";

export interface ErrorText {
  title: string;
  hint: string;
  /** Whether trying again can plausibly help. */
  retry: boolean;
}

const TEXTS: Record<string, ErrorText> = {
  invalid_url: {
    title: "Das sieht nicht nach einem gültigen Link aus.",
    hint: "Kopiere die Adresse direkt aus dem Browser oder über „Teilen → Link kopieren“.",
    retry: false,
  },
  invalid_query: {
    title: "Diese Suche ist zu lang.",
    hint: "Bis zu 200 Zeichen sind möglich.",
    retry: false,
  },
  tool_missing: {
    title: "Ein Bestandteil von LOADO fehlt.",
    hint: "Bitte installiere LOADO neu.",
    retry: false,
  },
  timeout: {
    title: "Die Plattform antwortet nicht.",
    hint: "Prüfe deine Internetverbindung und versuche es erneut.",
    retry: true,
  },
  playlist: {
    title: "Das ist eine Playlist.",
    hint: "Füge den Link einzeln oben ein. Dann kannst du die Videos auswählen.",
    retry: false,
  },
  live: {
    title: "Dieser Livestream läuft gerade.",
    hint: "Livestreams lassen sich herunterladen, sobald sie beendet sind.",
    retry: false,
  },
  upcoming: {
    title: "Dieses Video ist noch nicht erschienen.",
    hint: "Versuche es nach der Veröffentlichung erneut.",
    retry: false,
  },
  private: {
    title: "Dieses Video ist privat.",
    hint: "Nur die Person, die es hochgeladen hat, und freigegebene Personen können es sehen.",
    retry: false,
  },
  unavailable: {
    title: "Dieses Video ist nicht verfügbar.",
    hint: "Es wurde möglicherweise gelöscht, oder der Link ist unvollständig.",
    retry: false,
  },
  age_restricted: {
    title: "Dieses Video ist altersbeschränkt.",
    hint: "Die Plattform zeigt es nur nach einer Anmeldung. LOADO arbeitet ohne Konto und kann es nicht laden.",
    retry: false,
  },
  bot_check: {
    title: "Die Plattform möchte bestätigen, dass du kein Bot bist.",
    hint: "Warte ein paar Minuten und versuche es dann erneut.",
    retry: true,
  },
  login_required: {
    title: "Für dieses Video ist eine Anmeldung nötig.",
    hint: "Die Plattform zeigt es nur angemeldeten Personen. LOADO arbeitet ohne Konto und kann es nicht laden.",
    retry: false,
  },
  geo_blocked: {
    title: "Dieses Video ist in deinem Land nicht verfügbar.",
    hint: "Die Plattform hat es für deine Region gesperrt.",
    retry: false,
  },
  members_only: {
    title: "Dieses Video ist nur für Kanalmitglieder.",
    hint: "Inhalte für Mitglieder können nicht heruntergeladen werden.",
    retry: false,
  },
  network: {
    title: "Keine Verbindung zur Plattform.",
    hint: "Prüfe deine Internetverbindung und versuche es erneut.",
    retry: true,
  },
  rate_limited: {
    title: "Zu viele Anfragen in kurzer Zeit.",
    hint: "Warte einige Minuten und versuche es dann erneut.",
    retry: true,
  },
  format_unavailable: {
    title: "Diese Qualität ist für das Video nicht verfügbar.",
    hint: "Wähle eine andere Qualität und versuche es erneut.",
    retry: false,
  },
  forbidden: {
    title: "Die Plattform hat den Download vorübergehend verweigert.",
    hint: "Versuche es in ein paar Minuten erneut.",
    retry: true,
  },
  disk_full: {
    title: "Nicht genug Speicherplatz.",
    hint: "Gib auf dem Laufwerk Platz frei und versuche es erneut.",
    retry: true,
  },
  file_missing: {
    title: "Die Datei wurde nicht gefunden.",
    hint: "Sie wurde vermutlich verschoben oder gelöscht.",
    retry: false,
  },
  interrupted: {
    title: "Mehrmals unterbrochen, weil LOADO beendet wurde.",
    hint: "Starte den Download erneut.",
    retry: true,
  },
  drm: {
    title: "Dieses Video ist kopiergeschützt.",
    hint: "Kopiergeschützte Inhalte lassen sich nicht herunterladen.",
    retry: false,
  },
  invalid_section: {
    title: "Der Ausschnitt passt nicht zum Video.",
    hint: "Unter „Details“ steht, woran es liegt.",
    retry: false,
  },
  client_not_installed: {
    title: "Dieses Programm ist auf diesem Computer nicht installiert.",
    hint: "Installiere es und versuche es dann erneut.",
    retry: false,
  },
  config_unreadable: {
    title: "Die Konfigurationsdatei des Programms ist nicht lesbar.",
    hint: "LOADO hat sie nicht verändert. Unter „Details“ steht, welche Datei betroffen ist.",
    retry: false,
  },
  unsupported_url: {
    title: "Hier findet LOADO kein Video.",
    hint: "Öffne das Video selbst und kopiere dessen Link. Vielleicht wird diese Seite auch nicht unterstützt.",
    retry: false,
  },
};

const FALLBACK: ErrorText = {
  title: "Etwas ist schiefgelaufen.",
  hint: "Versuche es erneut. Wenn es weiterhin nicht klappt, steht unter „Details“ der genaue Fehler.",
  retry: true,
};

export function describeError(error: AppError): ErrorText {
  return TEXTS[error.code] ?? FALLBACK;
}
