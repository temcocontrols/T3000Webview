# Device Configuration

## Configuring Your Device

Learn how to set up and customize your `<app>` device settings.

### Where to Find Settings

1. Open your device in `<app>`
2. Click on the **Settings** tab
3. You'll see all configuration options

### Basic Setup

**Give Your Device a Name:**
- Find "Device Name" field
- Type a friendly name (like "Main Lobby Controller")
- This helps you identify it later

**Set the Location:**
- Enter where the device is installed
- Examples: "Building A - 2nd Floor", "Mechanical Room"

### Network Connection

**Setting IP Address:**

Your device needs an IP address to communicate on the network.

- **IP Address**: Like a phone number for your device (e.g., 192.168.1.100)
- **Subnet Mask**: Usually 255.255.255.0 (ask your IT department if unsure)
- **Gateway**: The router address (usually ends in .1, like 192.168.1.1)

**Tip:** Write down these settings! You'll need them if you ever reset the device.

### Time Settings

**Keep Your Device's Clock Accurate:**

1. **Time Zone**: Select your local timezone
2. **NTP Server** (automatic time): Enter `pool.ntp.org` or ask IT
3. **Sync Interval**: Set to 24 hours for daily updates

**Why time matters:**
- Schedules run at correct times
- Trend logs show accurate timestamps
- Alarms are properly timestamped

### What Features to Enable

Check these boxes to turn features on:

- **Trend Logging** - Save historical data (recommended)
- **Alarms** - Get notified of problems (recommended)
- **Schedules** - Automate operations (if needed)
- **Remote Access** - Access from other locations (optional)

### Saving Your Changes

**Important Steps:**

1. Make your changes
2. Click **Apply** - This tests your settings
3. Wait to see if device responds (usually 5-10 seconds)
4. If everything works, click **Save**

 **Warning:** Some changes require the device to restart. You might lose connection for 1-2 minutes.

### Backing Up Your Settings

**Always backup before making big changes!**

**To Save Configuration:**
1. Go to Settings > Backup
2. Click "Export Configuration"
3. Save the file somewhere safe (name it with today's date)

**To Restore Configuration:**
1. Go to Settings > Restore
2. Click "Choose File"
3. Select your backup file
4. Click "Import"

### Quick Troubleshooting

**Can't save settings?**
- Check if device is online
- Make sure no one else is editing it
- Try refreshing the page

**Device won't connect after changing IP?**
- The IP address might be wrong
- Restore from backup
- Contact your network administrator

### Getting Help

Need assistance with configuration? Switch to the **Technical** tab for advanced options and code examples.
