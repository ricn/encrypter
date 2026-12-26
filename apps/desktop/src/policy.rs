use crate::{
    desktop::{Desktop, Screen},
    ui::*,
};
use gpui::{prelude::*, *};
use gpui_component::{IconName, h_flex, v_flex};
use mooseoft_app::{self as core, CompanyPolicy, CompanyRecoveryDevice, Recovery};
use std::{fs::File, io::Write, path::PathBuf};

fn recovery_warning(message: &str) -> Div {
    crate::views::notification(
        "recovery-device-warning",
        message,
        IconName::TriangleAlert,
        RED,
        0xffeee8,
    )
}

impl Desktop {
    pub(crate) fn managed_contact(&self, cx: &mut Context<Self>) -> Div {
        let mut panel = section().child(
            ink("Company recovery · Read only")
                .id("managed-contact")
                .test_support(),
        );
        if let Some(name) = &self.management.custodian {
            panel = panel.child(ink(name.clone()));
        }
        if let Some(id) = &self.management.recipient {
            panel = panel.child(self.fingerprint_value("Recovery identity", id, cx));
        }
        if let Some(head) = &self.management.device {
            panel = panel.child(self.public_value("IT-confirmed device", head, cx));
        }
        match self.management.renewal_deadline() {
            Ok(Some(until)) => {
                panel = panel.child(
                    ink(format!("IT renewal deadline · {until}"))
                        .id("managed-deadline")
                        .test_support(),
                );
            }
            Err(_) => {
                return panel.child(recovery_warning("Invalid renewal deadline. Contact IT."));
            }
            Ok(None) => {}
        }
        panel.child(note(
            "IT manages this contact and renews it for everyone on this computer.",
        ))
    }

    pub fn policy_view(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        if self.management.managed {
            return self.managed_contact(cx);
        }
        let Some(profile) = self.profile() else {
            return self.require_identity(cx);
        };
        let header = illustrated_header(
            "Company recovery",
            "Manage offline recovery for the selected identity.",
            art::RECOVERY_ART,
            0xeee0bf,
        );
        let mut body = v_flex().gap_4();
        if self.screen == Screen::IssuePolicy {
            let authority =
                self.fingerprint_reader("Signing authority", profile.card.fingerprint(), w, cx);
            let name = &profile.card.state().name;
            let instructions = format!(
                "Enter the 24 words for the signing authority, {name}. The recovery contact can be someone else."
            );
            let recipient = self.input(
                "policy-recipient",
                "Leave blank to use this identity",
                false,
                w,
                cx,
            );
            let revision = self.input("revision", "1 for the first policy", false, w, cx);
            return body.child(
                sheet()
                    .child(illustrated_header(
                        "Issue a signed policy",
                        instructions,
                        art::RECOVERY_ART,
                        0xeee0bf,
                    ))
                    .child(
                        v_flex()
                            .p_4()
                            .gap_3()
                            .child(authority)
                            .child(field("Recovery contact name or fingerprint", &recipient))
                            .child(field("Revision", &revision))
                            .child(self.recovery_words(w, cx)),
                    )
                    .child(
                        sheet_footer().child(
                            div().child(
                                button("issue-policy", "Sign and save policy…")
                                    .icon(art::EXPORT)
                                    .primary()
                                    .on_click(cx.listener(|v, _, w, cx| v.issue_policy(w, cx))),
                            ),
                        ),
                    ),
            );
        }
        let status = match profile.company_policy() {
            Some(p) => {
                let status = v_flex()
                    .p_4()
                    .gap_2()
                    .child(ink(format!("Required recipient · {}", p.name)))
                    .child(self.fingerprint_value("Recovery identity", &p.recipient, cx));
                let status = match &self.recovery_device {
                    Some(CompanyRecoveryDevice::ThisProfile) => status.child(self.public_value(
                        "Recovery device code (this profile)",
                        profile.card.head(),
                        cx,
                    )),
                    Some(CompanyRecoveryDevice::VerifiedContact { code, renew_before }) => status
                        .child(self.public_value("Locally verified recovery device code", code, cx))
                        .child(note(format!(
                            "Renew the contact card and device confirmation before {renew_before}."
                        ))),
                    Some(CompanyRecoveryDevice::NeedsConfirmation) => status.child(recovery_warning(
                        "Sending paused. Ask the custodian for the current device code over an independent channel, then verify it in Contacts.",
                    )),
                    Some(CompanyRecoveryDevice::Unavailable(error)) => status.child(recovery_warning(
                        &format!("Recovery contact needs attention · {}", error.root_cause()),
                    )),
                    None => status,
                };
                status
                    .child(self.fingerprint_reader("Signing authority", &p.issuer, w, cx))
                    .child(note(format!("Installed revision {}", p.revision)))
            }
            None => v_flex()
                .p_4()
                .gap_1()
                .child(ink("Personal profile"))
                .child(note(
                    "Install a policy to include company recovery on new signed archives.",
                )),
        };
        body = body.child(sheet().child(header).child(status));
        if let Some((_, p)) = &self.pending_policy {
            return body.child(
                section()
                    .child(ink(format!(
                        "Install revision {} for {}?",
                        p.revision,
                        profile.card.state().name
                    )))
                    .child(note(format!(
                        "{} will be able to decrypt new archives created by this profile.",
                        p.name
                    )))
                    .when(profile.company_policy().is_none(), |review| {
                        review.child(self.fingerprint_reader("Signing authority", &p.issuer, w, cx))
                    })
                    .child(self.fingerprint_value("Recovery identity", &p.recipient, cx))
                    .child(
                        div().child(
                            button("install-policy", "Install verified policy")
                                .icon(art::IMPORT)
                                .primary()
                                .on_click(cx.listener(|v, _, w, cx| {
                                    v.install_reviewed_policy(w, cx);
                                })),
                        ),
                    )
                    .child(self.nav_button("cancel-policy", "Cancel", Screen::CompanyPolicy, cx)),
            );
        }
        let pinned = profile.company_policy().map(|p| p.issuer.clone());
        let mut install = section().child(ink("Install a signed policy")).child(note(
            "Import and verify the recovery contact in Contacts first.",
        ));
        if pinned.is_none() {
            let input = self.input(
                "authority",
                "Fingerprint obtained independently from your administrator",
                false,
                w,
                cx,
            );
            install = install.child(field("Trusted authority fingerprint", &input));
        }
        body.child(
            install.child(
                h_flex().child(
                    button("choose-policy", "Choose policy file…")
                        .icon(IconName::FolderOpen)
                        .on_click(cx.listener(move |v, _, w, cx| {
                            let authority =
                                pinned.clone().unwrap_or_else(|| v.value("authority", cx));
                            v.pick(
                                false,
                                "Choose signed company policy",
                                w,
                                cx,
                                move |v, path, w, cx| {
                                    v.preview_policy(path, authority, w, cx);
                                },
                            );
                        })),
                ),
            ),
        )
        .child(
            h_flex().child(
                self.nav_button(
                    "issue-policy-page",
                    "Issue a policy…",
                    Screen::IssuePolicy,
                    cx,
                )
                .ghost()
                .icon(IconName::Plus),
            ),
        )
    }
    fn issue_policy(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Ok(revision) = self
            .value("revision", cx)
            .trim()
            .parse::<std::num::NonZeroU64>()
        else {
            self.set_error(anyhow::anyhow!("Enter a positive revision number."), cx);
            return;
        };
        self.error = None;
        cx.notify();
        let Some(words) = self
            .recovery_words(w, cx)
            .update(cx, |entry, cx| entry.phrase(w, cx))
        else {
            return;
        };
        let recipient = self.value("policy-recipient", cx);
        // Keep only the validated mnemonic in the callback. Cancel drops it too.
        self.paper = None;
        self.save_as("company.policy", w, cx, move |v, path, w, cx| {
            let profile = v.active_profile();
            v.job(
                "Signing the company policy…",
                w,
                cx,
                move || {
                    let recipient = recipient.trim();
                    let bytes = profile?.issue_company_policy(
                        &Recovery::derive(&words)?,
                        (!recipient.is_empty()).then_some(recipient),
                        revision.get(),
                    )?;
                    core::publish(&path, |f| Ok(f.write_all(&bytes)?))?;
                    Ok(path)
                },
                |v, path, w, cx| {
                    v.navigate(Screen::CompanyPolicy, w, cx);
                    v.info = Some(format!("Signed policy saved to {}", path.display()));
                },
            );
        });
    }

    pub(crate) fn preview_policy(
        &mut self,
        path: PathBuf,
        authority: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.job(
            "Verifying the signed policy…",
            w,
            cx,
            move || {
                let bytes = core::read_signed_record(File::open(path)?)?;
                let policy = CompanyPolicy::verify_authority(&bytes, &authority)?;
                Ok((bytes, policy))
            },
            |v, verified, _, _| v.pending_policy = Some(verified),
        );
    }

    pub(crate) fn install_reviewed_policy(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some((bytes, p)) = self.pending_policy.take() else {
            return;
        };
        let profile = self.active_profile();
        self.job(
            "Installing the company policy…",
            w,
            cx,
            move || profile?.install_company_policy(&bytes, &p.issuer),
            |v, (), w, cx| {
                v.navigate(Screen::CompanyPolicy, w, cx);
                v.info = Some("Company recovery policy installed.".into());
            },
        );
    }
}
