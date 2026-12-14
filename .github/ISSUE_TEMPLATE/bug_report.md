name: Bug report
description: Report a bug in Ausplit
title: "[Bug]: "
labels: ["bug"]
body:
  - type: input
    id: windows-build
    attributes:
      label: Windows 11 Build
      placeholder: e.g. Windows 11 24H2 / 26300
    validations:
      required: true
  - type: input
    id: devices
    attributes:
      label: Audio Devices
      placeholder: e.g. Wired Headphones, Bluetooth Speaker
    validations:
      required: true
  - type: textarea
    id: steps
    attributes:
      label: Steps to Reproduce
      placeholder: |
        1. Open Ausplit
        2. Click ...
    validations:
      required: true
  - type: textarea
    id: logs
    attributes:
      label: Log Output (if any)
      render: text
