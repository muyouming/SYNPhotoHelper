# Synology DSM7 SPK Package Development Guide

This guide provides step-by-step instructions for creating a Synology DSM7 package (SPK) based on real-world experience building the HelloWorld demo app.

## Table of Contents

1. [Overview](#overview)
2. [Package Structure](#package-structure)
3. [Required Files](#required-files)
4. [Native DSM Window (Advanced)](#native-dsm-window-advanced)
5. [Common Pitfalls and Solutions](#common-pitfalls-and-solutions)
6. [Building and Testing](#building-and-testing)
7. [Debugging Tips](#debugging-tips)
8. [Complete Working Example](#complete-working-example)

## Overview

A Synology package (SPK) is essentially a tar archive containing your application files, metadata, and installation scripts. DSM7 has strict security requirements that differ significantly from DSM6.

### Key DSM7 Changes

1. **No root privileges** - Packages cannot run as root
2. **Mandatory privilege configuration** - Must include `conf/privilege` file
3. **Automatic symlink creation** - DSM creates symlinks for web content
4. **Package user isolation** - Each package runs as its own user

## Package Structure

```
YourPackage/
├── INFO                    # Package metadata (required)
├── PACKAGE_ICON.PNG       # 72x72 icon (required)
├── PACKAGE_ICON_256.PNG   # 256x256 icon (required)
├── conf/                  # Configuration directory (required for DSM7)
│   └── privilege          # Privilege configuration (required)
├── scripts/               # Lifecycle scripts (optional)
│   └── start-stop-status  # Service control script
└── package.tgz           # Application files (required)
    └── ui/               # Web interface and desktop config
        ├── config        # Desktop app configuration
        ├── Main.js       # ExtJS window definition (optional, for native window)
        ├── index.html    # Your web interface
        └── images/       # Application icons (MUST be in ui/images/)
            ├── icon_16.png
            ├── icon_24.png
            ├── icon_32.png
            ├── icon_48.png
            ├── icon_64.png
            ├── icon_72.png
            ├── icon_128.png  # Required for some DSM versions
            └── icon_256.png
```

## Required Files

### 1. INFO File

The INFO file contains package metadata. Here's a working example:

```bash
package="HelloWorld"
version="1.0-0006"
description="A simple Hello World demo application for Synology DSM7"
arch="noarch"
maintainer="Your Name"
displayname="Hello World Demo"
os_min_ver="7.0-40000"
dsmuidir="ui"
dsmappname="com.example.helloworld"
adminport="8080"
checkport="yes"
thirdparty="yes"
beta="no"
reloadui="yes"
```

**Important fields:**
- `os_min_ver`: Must be at least "7.0-40000" for DSM7
- `arch`: Use "noarch" for platform-independent packages
- `dsmuidir`: Directory containing desktop app config (usually "ui")
- `dsmappname`: Unique app identifier
- `version`: Format is "major.minor-build" (always increment build numbers!)

### 2. conf/privilege File

**CRITICAL FOR DSM7!** This file prevents the "runs with root privileges" error.

```json
{
  "defaults": {
    "run-as": "package"
  }
}
```

This minimal configuration tells DSM7 to run your package with its own user privileges, not as root.

### 3. Desktop App Configuration (ui/config)

This JSON file configures how your app appears in the DSM desktop:

```json
{
    ".url": {
        "com.example.helloworld": {
            "type": "url",
            "icon": "images/icon_{0}.png",
            "title": "Hello World Demo",
            "desc": "A simple Hello World demo application",
            "url": "/webman/3rdparty/HelloWorld/index.html",
            "allUsers": true,
            "protocol": "http"
        }
    }
}
```

**Key points:**
- The URL path `/webman/3rdparty/[PackageName]/` is automatically mapped to your `ui/` directory
- Use `{0}` in icon path for automatic size selection

### 4. Native DSM Window (Advanced)

To make your app open in a native DSM window (like Aria2) instead of a browser tab, you need to create an ExtJS-based application.

#### Required Files

**ui/Main.js** - ExtJS application definition:

```javascript
Ext.define('SYNO.SDS.YourPackage.Instance', {
    extend: 'SYNO.SDS.AppInstance',
    appWindowName: 'SYNO.SDS.YourPackage.Main',
    constructor: function() {
        this.callParent(arguments);
    }
});

Ext.define('SYNO.SDS.YourPackage.Main', {
    extend: 'SYNO.SDS.AppWindow',
    appInstance: null,

    constructor: function(cfg) {
        this.appInstance = cfg.appInstance;

        var config = Ext.apply({
            resizable: true,
            maximizable: true,
            minimizable: true,
            width: 800,
            height: 600,
            layout: 'fit',
            items: [
                new Ext.BoxComponent({
                    height: "100%",
                    html: '<iframe src="/webman/3rdparty/YourPackage/index.html" frameborder="0" marginheight="0" marginwidth="0" width="100%" height="100%"></iframe>'
                })
            ]
        }, cfg);

        this.callParent([config]);
    }
});
```

**ui/config** - Native app configuration:

```json
{
    "Main.js": {
        "SYNO.SDS.YourPackage.Instance": {
            "type": "app",
            "version": "1.0",
            "desc": "Your Package Description",
            "icon": "images/icon_{0}.png",
            "title": "Your Package Title",
            "allowMultiInstance": false,
            "appWindow": "SYNO.SDS.YourPackage.Main"
        },
        "SYNO.SDS.YourPackage.Main": {
            "type": "lib",
            "title": "Your Package Title",
            "icon": "images/app_{0}.png"
        }
    }
}
```

**Updated package structure with native window:**

```
package.tgz/
└── ui/
    ├── config        # Native app configuration
    ├── Main.js       # ExtJS window definition
    ├── index.html    # Your web content
    └── images/       # App icons (MUST be here!)
        ├── icon_16.png
        ├── icon_24.png
        ├── icon_32.png
        ├── icon_48.png
        ├── icon_64.png
        ├── icon_72.png
        ├── icon_128.png
        └── icon_256.png
```

### 5. Web Content Location

**IMPORTANT:** Place your HTML files in the `ui/` directory, NOT in a separate `web/` directory!

```
package.tgz/
└── ui/
    ├── config        # Desktop configuration
    └── index.html    # Your web content goes here!
```

DSM automatically creates a symlink:
`/usr/syno/synoman/webman/3rdparty/[PackageName]` → `/var/packages/[PackageName]/target/ui/`

### 5. Scripts (Optional)

#### start-stop-status

Basic service control script:

```bash
#!/bin/sh
case "$1" in
    start)
        exit 0
        ;;
    stop)
        exit 0
        ;;
    status)
        exit 0
        ;;
    *)
        exit 1
        ;;
esac
```

## Common Pitfalls and Solutions

### 1. "Runs with root privileges" Error

**Problem:** Package tries to run with root privileges (forbidden in DSM7)

**Solution:** 
- Create `conf/privilege` file with `"run-as": "package"`
- Remove any `run_as_root` settings from INFO file
- Don't request root in any scripts

### 2. "Page not found" Error

**Problem:** Web interface returns 404 error at `/webman/3rdparty/YourPackage/`

**Solution:**
- Put HTML files in `ui/` directory, not `web/`
- Don't create custom symlinks - DSM handles this automatically
- Ensure `dsmuidir="ui"` in INFO file

### 3. "Invalid file format" Error

**Problem:** Package won't install due to format issues

**Solution:**
- Ensure proper tar structure (files at root, not in subdirectory)
- Check all required files are present
- Verify JSON syntax in config files

### 4. Icons Not Showing

**Problem:** Package or app icons don't appear in DSM desktop/app list

**Solution:**
- **Icons MUST be in `ui/images/` directory**, not at package root
- **Use `icon_XX.png` naming**, NOT `app_XX.png`
- **Include all required sizes**: 16, 24, 32, 48, 64, 72, 128, 256
- **Reference in config**: `"icon": "images/icon_{0}.png"`
- Use PNG format with transparency support
- Package icons (PACKAGE_ICON.PNG) go at SPK root, app icons go in ui/images/

## Building and Testing

### Proper Build Process

**IMPORTANT:** Follow these steps IN ORDER for every build to ensure proper version tracking and avoid errors.

#### Step 1: Increment Version Number

Update the version in ALL relevant files:

```bash
# Update version in INFO file (e.g., 1.0-0013 → 1.0-0014)
# Edit: YourPackage/INFO
version="1.0-0014"

# If you have a server or application file with version info, update it too
# Example: YourPackage/package/server.py
'version': '1.0-0014'
```

#### Step 2: Create package.tgz

The package.tgz must contain your application files:

```bash
cd YourPackage
tar -czf package.tgz -C package .
```

#### Step 3: Build the SPK

**CRITICAL:** The SPK must have this exact structure:

```bash
tar -cf YourPackage_1.0-0014.spk INFO package.tgz scripts conf PACKAGE_ICON.PNG PACKAGE_ICON_256.PNG
```

**Common SPK Build Errors:**
- "Invalid file format" - Usually means package.tgz is missing or SPK structure is wrong
- Files must be at root level in the SPK, not in subdirectories
- Order doesn't matter, but all required files must be present

#### Step 4: Commit Changes

**ALWAYS commit after building**, including the SPK file:

```bash
git add -A
git commit -m "build: Version 1.0-0014 - Description of changes

- List key changes
- Include any fixes or features

🤖 Generated with [Claude Code](https://claude.ai/code)

Co-Authored-By: Claude <noreply@anthropic.com>"
```

#### Step 5: Push to Remote

```bash
git push origin [branch-name]
```

### Version Management

**Critical Rules:**
1. **Always increment build numbers** - Never reuse version numbers
2. **Sequential numbering** - 1.0-0001 → 1.0-0002 → 1.0-0003 → etc.
3. **Update everywhere** - Version must match in INFO file and any application files
4. **Commit immediately** - Every build must be committed and pushed
5. **Track in git** - This ensures reproducible builds and version history

### Testing Checklist

1. ✓ Package installs without privilege errors
2. ✓ Icon appears in Package Center
3. ✓ App icon appears in DSM main menu
4. ✓ Web interface loads correctly
5. ✓ Package can be stopped/started
6. ✓ Package uninstalls cleanly

## Debugging Tips

### SSH Access for Debugging

Connect to your Synology:
```bash
ssh -p 22 admin@your-nas-ip
```

### Useful Paths

- Installed packages: `/var/packages/`
- Package files: `/var/packages/[PackageName]/target/`
- Symlinks: `/usr/syno/synoman/webman/3rdparty/`
- Logs: `/var/log/packages/[PackageName].log`

### Debug Commands

```bash
# Check installed packages
ls -la /var/packages/

# Check package structure
ls -la /var/packages/YourPackage/target/

# Check symlinks
ls -la /usr/syno/synoman/webman/3rdparty/

# View package info
cat /var/packages/YourPackage/INFO
```

## Complete Working Example

Here's a minimal working HelloWorld package structure:

### Directory Structure
```
HelloWorld/
├── INFO
├── PACKAGE_ICON.PNG
├── PACKAGE_ICON_256.PNG
├── conf/
│   └── privilege
├── scripts/
│   └── start-stop-status
└── package/
    └── ui/
        ├── config
        ├── index.html
        └── images/
            ├── icon_16.png
            ├── icon_24.png
            ├── icon_32.png
            ├── icon_48.png
            ├── icon_64.png
            ├── icon_72.png
            ├── icon_128.png
            └── icon_256.png
```

### Files Content

**INFO:**
```bash
package="HelloWorld"
version="1.0-0001"
description="Hello World Demo for DSM7"
arch="noarch"
maintainer="Developer"
displayname="Hello World"
os_min_ver="7.0-40000"
dsmuidir="ui"
dsmappname="com.example.helloworld"
thirdparty="yes"
```

**conf/privilege:**
```json
{
  "defaults": {
    "run-as": "package"
  }
}
```

**package/ui/config:**

Option 1 - Browser Tab (Simple):
```json
{
    ".url": {
        "com.example.helloworld": {
            "type": "url",
            "icon": "images/icon_{0}.png",
            "title": "Hello World",
            "desc": "Demo Application",
            "url": "/webman/3rdparty/HelloWorld/index.html",
            "allUsers": true
        }
    }
}
```

Option 2 - Native DSM Window (Advanced):
```json
{
    "Main.js": {
        "SYNO.SDS.HelloWorld.Instance": {
            "type": "app",
            "version": "1.0",
            "desc": "Hello World Demo",
            "icon": "images/icon_{0}.png",
            "title": "Hello World",
            "allowMultiInstance": false,
            "appWindow": "SYNO.SDS.HelloWorld.Main"
        },
        "SYNO.SDS.HelloWorld.Main": {
            "type": "lib",
            "title": "Hello World",
            "icon": "images/app_{0}.png"
        }
    }
}
```
(Also requires Main.js file as shown in the Native DSM Window section)

**package/ui/index.html:**
```html
<!DOCTYPE html>
<html>
<head>
    <title>Hello World</title>
    <style>
        body {
            font-family: Arial, sans-serif;
            display: flex;
            justify-content: center;
            align-items: center;
            height: 100vh;
            margin: 0;
            background-color: #f5f5f5;
        }
        .container {
            text-align: center;
            padding: 40px;
            background: white;
            border-radius: 8px;
            box-shadow: 0 2px 10px rgba(0,0,0,0.1);
        }
        h1 { color: #3498db; }
    </style>
</head>
<body>
    <div class="container">
        <h1>Hello World!</h1>
        <p>Welcome to Synology DSM7</p>
    </div>
</body>
</html>
```

### Build Commands

```bash
# 1. Create package.tgz
cd HelloWorld
tar -czf package.tgz -C package .

# 2. Create SPK
tar -cf HelloWorld-1.0-0001.spk INFO PACKAGE_ICON.PNG PACKAGE_ICON_256.PNG package.tgz conf/ scripts/

# 3. Install via Package Center Manual Install
```

## Background Services

### Running HTTP Services with Native Windows

When running a background HTTP service (e.g., on port 8088) that needs to communicate with a native DSM window:

#### CORS Configuration

Your HTTP server MUST include proper CORS headers to work with iframe content:

```python
# Example Python HTTP server with CORS
def do_OPTIONS(self):
    # Handle preflight requests
    self.send_response(200)
    self.send_header('Access-Control-Allow-Origin', '*')
    self.send_header('Access-Control-Allow-Methods', 'GET, OPTIONS')
    self.send_header('Access-Control-Allow-Headers', 'Content-Type')
    self.end_headers()

def do_GET(self):
    self.send_response(200)
    self.send_header('Content-Type', 'application/json')
    self.send_header('Access-Control-Allow-Origin', '*')
    self.send_header('Access-Control-Allow-Methods', 'GET, OPTIONS')
    self.send_header('Access-Control-Allow-Headers', 'Content-Type')
    self.end_headers()
```

#### Service Management

Use the start-stop-status script to manage your service lifecycle:

```bash
#!/bin/sh
PACKAGE_NAME="YourPackage"
PACKAGE_DIR="/var/packages/${PACKAGE_NAME}"
PID_FILE="${PACKAGE_DIR}/var/server.pid"
LOG_FILE="${PACKAGE_DIR}/var/server.log"
SERVER_PORT=8088

case $1 in
    start)
        # Start your service
        cd "${PACKAGE_DIR}/target"
        python3 server.py $SERVER_PORT >> "$LOG_FILE" 2>&1 &
        ;;
    stop)
        # Stop your service using PID file
        if [ -f "$PID_FILE" ]; then
            PID=$(cat "$PID_FILE")
            kill "$PID"
            rm -f "$PID_FILE"
        fi
        ;;
    status)
        # Check service status
        if [ -f "$PID_FILE" ]; then
            PID=$(cat "$PID_FILE")
            if kill -0 "$PID" 2>/dev/null; then
                exit 0  # Running
            fi
        fi
        exit 3  # Not running
        ;;
esac
```

#### INFO File Configuration for Services

Include these fields in your INFO file:

```bash
adminport="8088"      # Your service port
checkport="yes"       # Enable port checking
```

## Docker Integration with Synology SPK (CRITICAL KNOWLEDGE)

### The Correct Way: Docker Worker Configuration

**IMPORTANT:** The proper way to deploy Docker containers in Synology SPK packages is through the **Docker worker** configuration, NOT manual Docker commands!

#### ✅ CORRECT: Using Docker Worker (conf/resource)

Create a `conf/resource` file with Docker configuration:

```json
{
  "docker": {
    "services": [{
      "service": "servicename",
      "image": "docker/image",
      "container_name": "container_name",
      "tag": "latest",
      "restart": "always",
      "ports": [{
        "host_port": "8090",
        "container_port": "8000",
        "protocol": "tcp"
      }],
      "shares": [{
        "host_dir": "data",
        "mount_point": "/app/data"
      }],
      "environment": [{
        "key": "ENV_VAR",
        "value": "value"
      }]
    }]
  }
}
```

**How Docker Worker Works:**
1. DSM reads `conf/resource` during package installation
2. Docker worker automatically:
   - Pulls the specified Docker image
   - Creates the container with configured settings
   - Manages container lifecycle with package start/stop
   - Handles port mappings and volume mounts
3. No manual Docker commands needed in scripts!
4. Container is managed by DSM's Docker/Container Manager

#### ❌ WRONG: Manual Docker Commands

**DO NOT do this in postinst or other scripts:**
```bash
# WRONG - Don't manually manage containers
docker pull image:tag
docker run -d --name container -p 8090:8000 image:tag
docker start container
docker stop container
```

### Container Manager vs Docker

**DSM 7.2+ Change:** Docker was renamed to "Container Manager"

In your INFO file, use the correct dependency:
```bash
# For DSM 7.2+
install_dep_packages="ContainerManager>=18.09.0"

# For DSM 7.0-7.1
install_dep_packages="Docker>=18.09.0"
```

### Docker Permission Issues and Solutions

**Problem:** Package user can't access Docker commands for status checking

**Solution:** When using Docker worker, the package user doesn't need Docker access! For status checking, use these methods:

#### Method 1: Port Check (Most Reliable)
```python
def check_container_status():
    # Check if container port is accessible (no Docker permissions needed!)
    try:
        sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        sock.settimeout(1)
        result = sock.connect_ex(('localhost', 8090))  # Your container port
        sock.close()
        if result == 0:
            return "running"
    except:
        pass
    return "not_running"
```

#### Method 2: docker_inspect (May Need Permissions)
```bash
# Use Synology's docker_inspect utility
/usr/local/bin/docker_inspect container_name
```

### Complete Docker Integration Example

#### 1. INFO file with Container Manager dependency:
```bash
package="HelloWorld"
version="1.0-0023"
install_dep_packages="ContainerManager>=18.09.0"
```

#### 2. conf/resource with Docker worker:
```json
{
  "docker": {
    "services": [{
      "service": "helloworld",
      "image": "crccheck/hello-world",
      "container_name": "helloworld_container",
      "tag": "latest",
      "restart": "always",
      "ports": [{
        "host_port": "8090",
        "container_port": "8000",
        "protocol": "tcp"
      }]
    }]
  }
}
```

#### 3. Simple postinst (Docker worker handles everything):
```bash
#!/bin/sh
# Docker container is automatically managed by Docker worker
# No manual Docker commands needed!
exit 0
```

#### 4. start-stop-status with docker_inspect:
```bash
#!/bin/sh
CONTAINER_NAME="helloworld_container"
DOCKER_INSPECT="/usr/local/bin/docker_inspect"

case "$1" in
    status)
        # Check container status
        if [ -x "$DOCKER_INSPECT" ]; then
            "$DOCKER_INSPECT" "$CONTAINER_NAME" 2>/dev/null | grep -q '"Status": "running",' && exit 0
        fi
        exit 3
        ;;
esac
```

### Key Docker Integration Learnings

1. **Docker Worker is the Way**: Always use conf/resource, not manual commands
2. **Container Manager = Docker**: Remember the name change in DSM 7.2+
3. **No Root Needed**: Package runs as package user, Docker worker handles containers
4. **Port Check Works**: Most reliable way to check container status without permissions
5. **Automatic Management**: DSM handles entire container lifecycle

### Docker Debugging Commands

```bash
# SSH to Synology
ssh -p 11122 user@synology-ip

# Check if container is running
sudo docker ps | grep container_name

# Check container details
sudo /usr/local/bin/docker_inspect container_name

# Test container port
curl http://localhost:8090

# Check logs
sudo tail -f /var/packages/YourPackage/var/server.log

# Access debug endpoint (if implemented)
curl http://localhost:8088/debug
```

### Common Docker Integration Errors

| Error | Cause | Solution |
|-------|-------|----------|
| "Please install Docker" | Wrong dependency name | Use `ContainerManager` for DSM 7.2+ |
| Container not starting | Manual Docker commands | Use Docker worker in conf/resource |
| Can't check container status | No Docker permissions | Use port check method instead |
| Permission denied on docker.sock | Package user can't access Docker | Normal - use port check or docker_inspect |

## Summary

Key takeaways for successful DSM7 package development:

1. **Always include conf/privilege** with `"run-as": "package"`
2. **Put web content in ui/ directory**, not web/
3. **Let DSM handle symlinks** - don't create them manually
4. **Follow the 5-step build process** - Version increment → package.tgz → SPK → Commit → Push
5. **Test privilege settings** before distribution
6. **Follow the exact directory structure** shown above
7. **For native DSM windows** - Use ExtJS with Main.js and update config to type "app"
8. **App icons MUST be** in `ui/images/` named as `icon_XX.png` (not app_XX.png)
9. **For background services** - Include proper CORS headers for iframe communication
10. **Version tracking** - Every build must be committed and pushed to git

### Browser Tab vs Native Window

- **Browser Tab** (Simple): Use `"type": "url"` in config - opens in new browser tab
- **Native Window** (Advanced): Use `"type": "app"` with Main.js - opens in DSM desktop window like native apps

### Build Process Quick Reference

```bash
# 1. Update version in INFO and application files
# 2. Create package.tgz
cd YourPackage && tar -czf package.tgz -C package .
# 3. Build SPK
tar -cf YourPackage_1.0-XXXX.spk INFO package.tgz scripts conf PACKAGE_ICON.PNG PACKAGE_ICON_256.PNG
# 4. Commit all changes
git add -A && git commit -m "build: Version 1.0-XXXX - changes"
# 5. Push to remote
git push origin branch-name
```

With these guidelines, you should be able to create DSM7 packages without encountering the common errors that plagued our initial attempts.