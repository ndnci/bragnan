/** The invitations that wait for the answer of the person: each is accepted, or declined. */
import { Alert } from "react-native";
import { useTranslations } from "use-intl";
import { useAcceptInvitation, useEndInvitation, useMyInvitations, type Invitation } from "@/people";
import { useFailure } from "../failure";
import { Actions, Button, Card, Heading, Note } from "../kit";

export function MyInvitations() {
  const t = useTranslations("shared.people");
  const mine = useMyInvitations();
  if (!mine.data?.length) return null;
  return (
    <>
      <Heading icon="people">{t("forMe")}</Heading>
      {mine.data.map((i) => (
        <One key={i.id} invitation={i} />
      ))}
    </>
  );
}

function One({ invitation: i }: { invitation: Invitation }) {
  const t = useTranslations("shared.people");
  const failure = useFailure();
  const accept = useAcceptInvitation();
  const decline = useEndInvitation();
  const failed = (e: Error) => Alert.alert(failure(e));
  const place = i.workspace_name ?? t("thisInstance");
  const role = i.role === "admin" || i.role === "viewer" ? i.role : "member";
  const ask = () =>
    Alert.alert(t("sureDecline.title", { place }), t("sureDecline.what"), [
      { text: t("cancel"), style: "cancel" },
      {
        text: t("sureDecline.do"),
        style: "destructive",
        onPress: () => decline.mutate(i.id, { onError: failed }),
      },
    ]);
  return (
    <Card>
      <Note strong>
        {t("invitedYou", { name: i.invited_by_name ?? "", place, role: t(`roles.${role}`) })}
      </Note>
      <Note>{t(`rolesInfo.${role}`)}</Note>
      <Actions end>
        <Button small kind="neutral" label={t("decline")} busy={decline.isPending} onPress={ask} />
        <Button
          small
          label={t("accept")}
          busy={accept.isPending}
          onPress={() => accept.mutate(i.id, { onError: failed })}
        />
      </Actions>
    </Card>
  );
}
