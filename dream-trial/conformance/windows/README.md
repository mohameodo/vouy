# Windows engine under Wine, with the rules of NTFS

Wine lets a program do things with files that Windows 11 refuses. So a green run under plain Wine proves little. `strict.c` stands between the engine and Wine and refuses what Windows refuses. Needs Wine 9 (64 bit) and mingw-w64 on Linux.

    sh conformance/windows/build.sh ENGINE_EXE NEW_FOLDER
    python3 conformance/run.py NEW_FOLDER/engine.py --windows

What it refuses:
- a folder is moved while any program has a file, folder or working directory open below it
- a read-only file is opened for writing, replaced or deleted without the flag for it
- a lock through a handle that is open only for appending
- a flush, a cut, a move, a delete or a change of facts through a handle without the right for it

Sharing modes and a working directory that is moved itself are refused by Wine already. Reading a locked range is not refused. The engine locks one byte far behind the end of any file, and `LOCK-OVER-DATA` in the log would show another lock.

Every refusal is a line in `NEW_FOLDER/strict.log`. `FLUSH-DENIED` for folders is normal: the standard library then opens the folder again with the right to write.

A file `NEW_FOLDER/scanner` with the text `60` plays a virus scanner: a file can not be moved or deleted in the first 60 milliseconds after it was written, and neither can the folder that has it.

Commands and servers run on the Linux side, through `unix.c`. PowerShell itself is not tested here. `newer.c` has the calls of Windows 11 that Wine 9 lacks.

`lib/windows.py` names the scenarios that can not run this way, each with its reason. Commands on the Unix side can not start the Windows engine, so `vouy mcp call` from a command is not tested here. Links that a scenario makes on the Unix side look like plain files to Wine, so the checks for links need a real Windows.
