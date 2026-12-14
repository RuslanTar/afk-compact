winkit: the Windows PC test kit of the helper port (the Windows kit)

1. This folder must sit at a path with no spaces, such as C:\winkit or C:\Users\Public\winkit,
   and not inside a git repo's folder or a .planning folder. Unpack the zip with Windows'
   own tar, in PowerShell: & "$env:SystemRoot\System32\tar.exe" -xf <zip> -C C:\
   It restores each file's time, which the first check (kit-verify) compares, and kit-verify
   also checks that every file of the zip is here (KIT.json's count); if that check fails,
   nothing else runs. If only file times differ again after a second unpack, run.cmd
   -AcceptTimes runs the steps anyway.
   The folder holds run.cmd, run.ps1, this file and r (the snapshot of the repo the tests run
   in). A run adds w, logs, logs-out, gb and (when the kit carries Python) python-<arch>
   beside r. Its work folders go to w (w\t and w\rt), where the folders of failed tests stay
   for reading. Only the replay still works in r\tmp while it runs: the records made in the
   repo's tmp folder need a folder inside a git work tree whose tmp folder git ignores, as the
   snapshot's is (they were made so), and it removes each one after its record.
2. Close every Git Bash window first. Double-click run.cmd (or, in PowerShell,
   Start-Process C:\winkit\run.cmd -ArgumentList '-Quick', which leaves out the Perl suite;
   the replay is most of the run). One run at a time: do
   not start a second run, of this kit or of another copy, before the first prints DONE (a
   second one stops at once and says so).
   PC times measured on a Windows PC: main run 101.1 min, of it replay-perl
   83.9 min and perl-suite 14.1 min (so run.cmd -Quick about 87.0 min); extra run 1.9 min
   (the seven extra steps); probes run 5.3 min.
   A run of the Perl suite alone (run.cmd -Only perl-suite) also runs with nothing else open.
3. When it says DONE, copy every zip in logs-out back to the Mac.
4. Delete this folder when no more runs are planned. The run writes only into it. If a gb
   folder is still in it (a run that was stopped), first run  cmd /c rmdir C:\winkit\gb  in
   PowerShell: gb is a link to Git for Windows, and cmd's rmdir removes the link alone. Do not
   delete gb with Remove-Item.

The run installs nothing and changes no setting of this PC, so the tests see the PC as it
is set up. The opt-in probes (run.cmd -Probes) use the Claude Code that is installed and
logged in on this PC as usual.

The steps, the times and what each result unblocks: r\tests\windows\WINDOWS-PC-RUNBOOK.md in
this folder.
