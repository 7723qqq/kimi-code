import * as React from 'react';
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { t } from "@/i18n";
import { useSettingsStore } from "@/stores";

interface BusinessMembershipRevokedDialogProps {
  onConfirm: () => void;
}

export function BusinessMembershipRevokedDialog({
  onConfirm,
}: BusinessMembershipRevokedDialogProps) {
  const {
    membershipRevokedOpen,
    membershipRevokedMessage,
    acknowledgeMembershipRevoked,
  } = useSettingsStore();

  const handleConfirm = () => {
    acknowledgeMembershipRevoked();
    onConfirm();
  };

  return (
    <AlertDialog open={membershipRevokedOpen}>
      <AlertDialogContent
        onEscapeKeyDown={(event) => {
          event.preventDefault();
        }}
      >
        <AlertDialogHeader>
          <AlertDialogTitle>{t('businessRevoked.title')}</AlertDialogTitle>
          <AlertDialogDescription>{membershipRevokedMessage}</AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogAction onClick={handleConfirm}>{t('businessRevoked.confirm')}</AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
