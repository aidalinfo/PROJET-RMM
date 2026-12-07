# Install on Android

Install the myIT Agent app on an Android phone or tablet, connect it to the console, then take control with the user’s consent. The app is not on the Play Store: it is installed from a file (APK).

## Prerequisites

- A phone or tablet running **Android 10 or later**. Tested on: Samsung Galaxy Tab A8 running Android 14.
- A role that can create enrollment tokens: see [Before you start](./getting-started.md#your-role-in-the-console).
- An Android version of the app published on the server by the instance administrator (**Agent updates**). Without it, the console says that no version is available.
- An Internet connection on the phone (Wi-Fi or mobile data).

> [!NOTE]
> On Android, the agent is for **attended support**: the user accepts each remote session, in front of their phone. Commands, the terminal, file transfer and scripts are not offered on Android.

## Step 1: get the app to the phone

There are two ways to get the app to the user.

**The organization’s download page**, a permanent link to send by email or message. An owner or administrator of the organization enables it:

1. Open **Settings › Security policies**, card “Android app download page”.
2. Turn on **Enable the download page**, then copy the **Page link** (`https://<console>/d/<identifier>`).
3. If you wish, set a **page password** (at least 8 characters): it is asked before downloading. Give it to the user separately.
4. Send the link to the phone’s user.

The page offers the latest published version of the app (version, size, SHA-256 fingerprint) and recalls the installation steps. It never gives an enrollment token: the phone is then connected with a QR code you give it separately (step 4).

**Regenerate the link** replaces the link: the old one stops working immediately. After 10 wrong passwords within 15 minutes, the page refuses attempts for a quarter of an hour. Every change to this setting, every download and every wrong password is written to the audit log.

**The download QR code**, when you are next to the phone: the **Add an Android phone** window (step 4) first shows a QR code that downloads the app. Its link is valid for a limited time, shown under the QR code.

## Step 2: install the app

On the phone, open the link (or scan the QR code with the camera), then tap **Download the app**. Then open the downloaded file. Android asks two questions, specific to apps installed outside the Play Store:

1. **Unknown apps**: Android asks you to allow installing from the browser. Tap “Settings”, turn on “Allow from this source”, then go back and tap “Install”.
2. **Play Protect**: if it shows a warning, tap “More details”, then “Install anyway”.

The app is called **myIT Agent**.

## Step 3: allow restricted settings

An app installed from a file cannot turn on an accessibility service until the user allows it: Android shows “Restricted setting”. Before turning on accessibility (step 5):

1. Open the app’s info page: **Settings › Apps › myIT Agent**.
2. Tap **⋮** at the top right, then **Allow restricted settings**, and confirm.

You do not have to look for that page: as long as remote control is not turned on, the app shows the **Turn on remote control** screen, whose button opens the right setting (the app info page if Android blocks it, otherwise the accessibility service). Then come back to the app: it checks by itself and moves on.

> [!TIP]
> If the ⋮ menu does not offer this option, first try to turn on the accessibility service (step 5): on some phones, the option only appears after Android has refused once.

On some devices, the app info page has **no ⋮ menu at all**, even after that refusal (seen on a Galaxy Tab A8, Android 14, One UI 6, Settings shown in two panes), and searching Settings does not find the option. The technician then lifts the block from a computer: developer options and **USB debugging** turned on on the device, device connected over USB, then:

```sh
adb shell cmd appops set fr.pulsemyit.rmm ACCESS_RESTRICTED_SETTINGS allow
```

Then turn on the accessibility service (step 5). Do not set this permission back to `ignore`: Android immediately turns off the accessibility service that was already on.

## Step 4: connect the phone to the console

In the console:

1. Open **Devices › Enrollment tokens**, then **Add an Android phone**. You can also start from **Add a device** (device list or enrollment tokens) and choose **Android (phone, tablet)** in the **Device operating system** list once the token is created: the window then shows the same QR codes.
2. Choose the destination group, the validity period and the number of uses, then create the token.
3. The window shows two QR codes: **1. Download the app** and **2. Enroll the phone**, with the SHA-256 fingerprint of the server certificate.

> [!WARNING]
> The enrollment QR code contains the token: it is shown only once. Show it to the phone before closing the window, and do not share it.

On the phone, open myIT Agent: the “Connect this device” screen appears. Tap **Scan the QR code**, allow camera access, then frame the enrollment QR code. The link it reads fills in the screen: check it, then tap **Connect**. Nothing is connected without this tap.

> [!NOTE]
> Scan this QR code **from the app**, not with the phone’s camera app: the camera app cannot open an enrollment link. Camera images stay on the phone: they are neither saved nor sent.

Without a camera, if you refuse camera access, or if the QR code cannot be scanned:

- **Paste**: paste the enrollment link (`rmm-enroll:v1?url=…&fp=…&token=…`) if it was sent to you;
- **Enter details**: enter the server address (`wss://…`), the certificate fingerprint (SHA-256) and the enrollment token.

The token can be used only once. Once connected, the phone appears in **Devices**, in the chosen group, with its inventory: model, Android version, security patch, battery, network, storage.

## Step 5: grant the permissions

The app’s **Permissions** screen lists what remains to be granted. Tap **Turn on** on each line:

1. **Notifications**: to alert the user of a remote session request.
2. **Full-screen requests**: the request shows like a call, even when the phone is locked.
3. **Accessibility service**: lets the technician touch the screen and type text. Without it, the technician can only **see** the screen. **Enable** opens the **Turn on remote control** screen: it explains what the accessibility service does (and does not do), then **Accept and open setting** leads to the right setting; **Decline** closes the screen. If it is greyed out, see step 3.

> [!NOTE]
> An app cannot grant itself accessibility: only the phone’s user can turn it on. As long as it is missing, the app reminds them: **Turn on remote control** screen when the app opens, a banner on the home screen and a persistent notification.
4. **Background operation**: keeps the phone reachable with the screen off (Android stops optimizing battery for the app).
5. **App updates**: lets the app install updates sent by the console, always after the user confirms. This line does not exist in the Google Play version of the app, which the Play Store updates.

When everything is granted, the screen shows “All required permissions are granted”. Tap **Continue**: the home screen shows “Connected to IT”.

## Remote control

From the phone’s page in the console, click **Remote control**. The user must be in front of the phone: they accept screen sharing **at every session**.

On the phone:

1. The request shows full screen, like a call: “… wants to take control”. The user chooses **Allow**, **View only** (the technician sees but cannot act) or **Decline**. Without an answer, the request is declined after 30 seconds.
2. Android then shows its own screen sharing dialog. If the phone offers to share a single app, choose **Entire screen**, then **Start**. Otherwise, just tap **Start**.
3. During the session, a border and a bubble remind the user that the screen is shared. The bubble lets them pause control (**Pause control**, then **Resume**); the notification lets them **Stop** the session at any time. Without accessibility (in **View only**, for example), the border and the bubble cannot be shown: a “Screen shared with …” notification then appears at the top of the screen and stays in the shade, with **Stop**.
4. **Locking the phone ends the session**: the technician does not see the lock screen and can no longer act. To resume, they send a new request, which the user accepts again.
5. At the end, the app shows a summary (duration, technician gestures, typed texts) and asks “Is your problem solved?”. **Not yet** sends a help request to the technician.

In the console, the technician touches the screen with the mouse (click to tap, hold and drag to swipe), has the **Back**, **Home**, **Recent apps** and **Notification shade** buttons, can **type text** into the phone’s focused field and **send a message** shown in the bubble. If the user pauses control, the screen stays visible but actions are no longer sent.

If accessibility is not turned on on the phone, the console bar shows **Control unavailable: accessibility is not turned on on the phone** and the buttons are disabled: the screen stays visible. Click **Ask to turn it on**: the phone shows the **Turn on remote control** screen (or a notification to tap). As soon as the user has turned the service on, the controls come back, without reopening the session. On the phone, after **Allow**, that screen also opens by itself when accessibility is missing.

## Ask for help from the phone

On the app’s home screen, the user taps **Ask for help**, describes the problem in a few words if they wish, then taps **Send**.

In the console, the phone shows the **Help request** badge in **Devices** (filter “Help requests”), and its page shows a banner with the message. **Remote control** closes the request; **Close** closes it without a remote session.

If the phone is not connected to the server, the app shows “Request not sent”: the request did not go out. The user checks their Internet connection and tries again, or contacts support another way.

## Update and uninstall

App updates are started from the console, as for the other agents; Android always asks for a confirmation on the phone. If the app was installed from **Google Play** (once your publisher has published it there), the Play Store updates it: a console campaign then shows this phone as “Unsupported”. To remove the app, the user first disconnects the phone. See [Update and uninstall](./update-uninstall.md#android-phones).

## Limitations

- **Android 10 or later** only.
- **No iOS or iPadOS**: Apple does not let an app control an iPhone or an iPad.
- No commands, terminal, file transfer, packages or logs on Android: only the inventory, remote control and help requests are offered.
- Remote control requires the user to be present: no unattended access.
