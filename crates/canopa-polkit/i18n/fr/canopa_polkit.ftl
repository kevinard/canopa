# Canopa : Agent d’authentification polkit.
# Traduction française : assistée par machine, à relire (machine-assisted, needs review).

## Authorization dialog. The request's own message comes from polkit, already
## translated.

polkit-title = Autorisation Canopa
polkit-window-title = Authentification requise
polkit-heading = Autoriser une modification du système
polkit-subtitle = Cette modification nécessite l’autorisation d’un administrateur
polkit-request-details = Détails de la demande
polkit-authenticate = Autoriser
polkit-cancel = Annuler
polkit-policy-details = Détails de la demande
polkit-back-to-authentication = Retour
polkit-waiting-for-authentication = En attente d’authentification…
polkit-failed = Mot de passe incorrect. Réessayez.
polkit-cancelling = Annulation de l’authentification…
polkit-your-account = Votre compte
polkit-user-id = Utilisateur n° { $uid }
polkit-uid = UID { $uid }
polkit-identity = { $username } (UID { $uid })
polkit-identity-named = { $name } · { $username } (UID { $uid })
polkit-process = Processus { $pid }
polkit-preview-message = Modifier les serveurs DNS
polkit-preview-prompt = Mot de passe :

polkit-fact-description = Demande
polkit-fact-action = Identifiant de l’action
polkit-fact-account = Compte
polkit-fact-requester = Demandé par
polkit-fact-publisher = Source de la règle
polkit-checking = Vérification…
# The card about the requesting program.
# $package is the name of a software package.
polkit-program-package = Fourni par le paquet { $package }
polkit-program-installed = Installé sur cet ordinateur
# For Python, a shell and other programs that run scripts.
polkit-program-scripts = Il peut exécuter n’importe quel script : vérifiez ce que vous avez lancé
polkit-program-replaced = Mis à jour ou supprimé depuis son lancement
polkit-program-other = Ce programme n’est pas installé
polkit-program-unknown = Programme inconnu
polkit-program-unexplained = Annulez si vous n’êtes pas à l’origine de cette demande
# $name is what the program calls itself.
polkit-program-claims = Il se présente comme « { $name } »
polkit-admin-required = Compte administrateur
# Label of the password field when PAM asks for a plain password.
polkit-admin-password = Mot de passe administrateur
polkit-your-password = Votre mot de passe
polkit-password-for = Mot de passe de { $name }
