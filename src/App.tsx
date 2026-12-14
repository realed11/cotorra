import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useState,
  useRef,
  type ReactNode,
} from "react";
import { useTranslation } from "react-i18next";
import { listen } from "@tauri-apps/api/event";
import {
  checkAccessibilityPermission,
  checkMicrophonePermission,
} from "tauri-plugin-macos-permissions-api";
import "./App.css";
import SecureInputWarning from "./components/SecureInputWarning";
import Footer from "./components/footer";
import { OnboardingFlow } from "./components/onboarding/OnboardingFlow";
import { ReturningPermissions } from "./components/onboarding/StandaloneScreens";
import {
  clearOnboardingProgress,
  type OnboardingStep as OnboardingPreviewStep,
} from "./components/onboarding/onboardingStore";
import { DebugSettings, ModelsSettings } from "./components/settings";
import { ErrorBoundary } from "./components/ErrorBoundary";
import { FileDropOverlay } from "./components/FileDropOverlay";
import {
  SECTIONS_CONFIG,
  type SettingsSection,
} from "./components/settings/sections";
import { Dictations } from "./components/dictations/Dictations";
import { AppShell, type Page } from "./components/shell/AppShell";
import { Home } from "./components/home/Home";
import { Dictionary } from "./components/dictionary/Dictionary";
import { Style } from "./components/style/Style";
import { Shortcuts } from "./components/shortcuts/Shortcuts";
import { WhatsNewGate } from "./components/whats-new";
import { useSettings } from "./hooks/useSettings";
import { useSettingsStore } from "./stores/settingsStore";
import { commands } from "@/bindings";
import { NoticePanel } from "@/components/notices/NoticePanel";
import { getLanguageDirection, initializeRTL } from "@/lib/utils/rtl";

// flow is first-run onboarding; the rest are single screens for returning users.
type OnboardingStep = "flow" | "permissions" | "done";

const renderSettingsContent = (
  section: SettingsSection,
  onPreviewOnboarding: (step: OnboardingPreviewStep) => void,
  onRunOnboarding: () => void,
  onSectionChange: (section: SettingsSection) => void,
) => {
  if (section === "models") {
    return (
      <ModelsSettings onChangeLanguages={() => onSectionChange("general")} />
    );
  }
  if (section === "debug") {
    return (
      <DebugSettings
        onPreviewOnboarding={onPreviewOnboarding}
        onRunOnboarding={onRunOnboarding}
      />
    );
  }

  const ActiveComponent =
    SECTIONS_CONFIG[section]?.component || SECTIONS_CONFIG.general.component;
  return <ActiveComponent />;
};

function App() {
  const { t, i18n } = useTranslation();
  const [onboardingStep, setOnboardingStep] = useState<OnboardingStep | null>(
    null,
  );
  const [onboardingPreview, setOnboardingPreview] =
    useState<OnboardingPreviewStep | null>(null);
  const [currentSection, setCurrentSection] =
    useState<SettingsSection>("general");
  const [page, setPage] = useState<Page>("home");
  const [settingsOpen, setSettingsOpen] = useState(false);
  // The indicator's button asked for the vocabulary's form.
  const [addingTerm, setAddingTerm] = useState(false);
  const startedAddingTerm = useCallback(() => setAddingTerm(false), []);
  // The history has its own page.
  const showHistory = useCallback(() => {
    setSettingsOpen(false);
    setPage("dictations");
  }, []);
  const { settings, updateSetting } = useSettings();
  const direction = getLanguageDirection(i18n.language);
  const refreshAudioDevices = useSettingsStore(
    (state) => state.refreshAudioDevices,
  );
  const refreshOutputDevices = useSettingsStore(
    (state) => state.refreshOutputDevices,
  );
  const hasCompletedPostOnboardingInit = useRef(false);
  const settingsScrollRef = useRef<HTMLDivElement>(null);
  // Reset the scroll position whenever the active section changes.
  useLayoutEffect(() => {
    settingsScrollRef.current?.scrollTo({ top: 0 });
  }, [currentSection]);

  useEffect(() => {
    checkOnboardingStatus();
  }, []);

  // "Settings..." of the menus (Cmd+,) and a notice's button open the
  // settings, at a section or where they were left.
  useEffect(() => {
    const unlisten = listen<string | null>("open-settings", ({ payload }) => {
      if (payload && payload in SECTIONS_CONFIG) {
        setCurrentSection(payload as SettingsSection);
      }
      setSettingsOpen(true);
    });
    return () => {
      void unlisten.then((stop) => stop());
    };
  }, []);

  // The indicator's "add a term" opens the vocabulary with its form ready.
  useEffect(() => {
    const unlisten = listen("add-term", () => {
      setSettingsOpen(false);
      setPage("dictionary");
      setAddingTerm(true);
    });
    return () => {
      void unlisten.then((stop) => stop());
    };
  }, []);

  // Initialize RTL direction when language changes
  useEffect(() => {
    initializeRTL(i18n.language);
  }, [i18n.language]);

  // Initialize Enigo, shortcuts, and refresh audio devices when main app loads
  useEffect(() => {
    if (onboardingStep === "done" && !hasCompletedPostOnboardingInit.current) {
      hasCompletedPostOnboardingInit.current = true;
      Promise.all([
        commands.initializeEnigo(),
        commands.initializeShortcuts(),
      ]).catch((e) => {
        console.warn("Failed to initialize:", e);
      });
      refreshAudioDevices();
      refreshOutputDevices();
    }
  }, [onboardingStep, refreshAudioDevices, refreshOutputDevices]);

  // Handle keyboard shortcuts for debug mode toggle
  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      // Check for Cmd+Shift+D or Ctrl+Shift+D
      const isDebugShortcut =
        event.shiftKey &&
        event.key.toLowerCase() === "d" &&
        (event.ctrlKey || event.metaKey);

      if (isDebugShortcut) {
        event.preventDefault();
        const currentDebugMode = settings?.debug_mode ?? false;
        updateSetting("debug_mode", !currentDebugMode);
      }
    };

    // Add event listener when component mounts
    document.addEventListener("keydown", handleKeyDown);

    // Cleanup event listener when component unmounts
    return () => {
      document.removeEventListener("keydown", handleKeyDown);
    };
  }, [settings?.debug_mode, updateSetting]);

  const revealMainWindowForPermissions = async () => {
    try {
      await commands.showMainWindowCommand();
    } catch (e) {
      console.warn("Failed to show main window for permission onboarding:", e);
    }
  };

  const checkOnboardingStatus = async () => {
    try {
      const settingsResult = await commands.getAppSettings();
      const hasCompletedOnboarding =
        settingsResult.status === "ok" &&
        settingsResult.data.onboarding_completed === true;

      if (hasCompletedOnboarding) {
        // Returning user - check if they need to grant permissions first
        try {
          const [hasAccessibility, hasMicrophone] = await Promise.all([
            checkAccessibilityPermission(),
            checkMicrophonePermission(),
          ]);
          if (!hasAccessibility || !hasMicrophone) {
            await revealMainWindowForPermissions();
            setOnboardingStep("permissions");
            return;
          }
        } catch (e) {
          console.warn("Failed to check macOS permissions:", e);
          // If we can't check, proceed to main app and let them fix it there
        }

        setOnboardingStep("done");
      } else {
        // New user - start full onboarding
        setOnboardingStep("flow");
      }
    } catch (error) {
      console.error("Failed to check onboarding status:", error);
      setOnboardingStep("flow");
    }
  };

  // Debug: the real onboarding from Welcome, for testing it end to end.
  const runOnboarding = () => {
    clearOnboardingProgress();
    setOnboardingStep("flow");
  };

  // Still checking onboarding status
  if (onboardingStep === null) {
    return null;
  }

  // Select the content for the current step. NoticePanel is rendered once,
  // beside this node, so errors surface on every step, including onboarding.
  let content: ReactNode;
  if (onboardingPreview) {
    // Previews render in the same top-level slot as real onboarding, inert:
    // no prompts, downloads or setting writes.
    content = (
      <>
        <OnboardingFlow
          preview
          previewStep={onboardingPreview}
          onComplete={() => setOnboardingPreview(null)}
        />
        <button
          type="button"
          onClick={() => setOnboardingPreview(null)}
          className="fixed top-4 end-4 z-50 rounded-lg border border-line bg-background px-4 py-2 text-sm font-medium text-text shadow-lg hover:bg-logo-primary/20 cursor-pointer"
        >
          {t("settings.debug.onboardingPreview.exitButton")}
        </button>
      </>
    );
  } else if (onboardingStep === "flow") {
    content = <OnboardingFlow onComplete={() => setOnboardingStep("done")} />;
  } else if (onboardingStep === "permissions") {
    content = (
      <ReturningPermissions onComplete={() => setOnboardingStep("done")} />
    );
  } else {
    content = (
      <div dir={direction}>
        <ErrorBoundary context="What's New">
          <WhatsNewGate />
        </ErrorBoundary>
        <AppShell
          page={page}
          onPageChange={setPage}
          settingsSection={settingsOpen ? currentSection : null}
          onSettingsSectionChange={(section) => {
            if (section) setCurrentSection(section);
            setSettingsOpen(section !== null);
          }}
          renderSettings={(section) => (
            <>
              <SecureInputWarning />
              {renderSettingsContent(
                section,
                setOnboardingPreview,
                runOnboarding,
                setCurrentSection,
              )}
            </>
          )}
          status={<Footer onShowHistory={showHistory} />}
        >
          {page === "home" && <Home onShowAll={showHistory} />}
          {page === "dictations" && <Dictations />}
          {page === "style" && <Style />}
          {page === "dictionary" && (
            <Dictionary
              startAdding={addingTerm}
              onStartedAdding={startedAddingTerm}
            />
          )}
          {page === "shortcuts" && <Shortcuts />}
        </AppShell>
        <FileDropOverlay onDropped={showHistory} />
      </div>
    );
  }

  return (
    <>
      {/* The title bar is hidden, so this strip is what moves the window. */}
      <div data-tauri-drag-region className="fixed inset-x-0 top-0 z-30 h-7" />
      {content}
      <NoticePanel />
    </>
  );
}

export default App;
