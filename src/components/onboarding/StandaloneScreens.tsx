import React from "react";
import { usePermissions } from "./usePermissions";
import { OnboardingShell } from "./OnboardingShell";
import { Permissions } from "./screens/Permissions";

/** Onboarding screens reused later: a revoked permission. */

export const ReturningPermissions: React.FC<{ onComplete: () => void }> = ({
  onComplete,
}) => {
  const permissions = usePermissions(false);
  if (!permissions.checked) return null;
  return (
    <OnboardingShell>
      <Permissions permissions={permissions} onContinue={onComplete} />
    </OnboardingShell>
  );
};
