<< Golden test: machine readings from @clpp.sys. The values change from
<< machine to machine, so this prints only what is always true. Windows and
<< Linux have every reading; other systems give empty readings for now, and
<< the test checks that instead.
link @clpp.sys as Sys
link @clpp.process as Process

bool full = Sys.os() == "windows" or Sys.os() == "linux"

float cpu = Sys.cpuUsage()
post("cpu use is a percentage: " .: (cpu >= 0 and cpu <= 100))
number cores = len(Sys.coreUsage())
post("one reading per core: " .: (full ? cores == Sys.cpuCount() : cores == 0))
post("cpu has a name: " .: (full ? Sys.cpuName() != "" : Sys.cpuName() == ""))

dictionary<string, number> mem = Sys.memory()
post("memory adds up: " .: (mem["used"] + mem["available"] == mem["total"] and (full ? mem["total"] > 0 : true)))
post("the machine is on: " .: (full ? Sys.uptime() > 0 : Sys.uptime() == 0))

bool diskOk = full ? len(Sys.disks()) > 0 : len(Sys.disks()) == 0
for (dictionary<string, any> d in Sys.disks()) {
    number total = d["total"]
    number free = d["available"]
    diskOk = diskOk and total > 0 and free <= total
}
post("disks have sizes: " .: diskOk)

bool found = false
for (dictionary<string, any> p in Sys.processes()) {
    number pid = p["pid"]
    if (pid == Process.pid()) {
        number memory = p["memory"]
        found = memory > 0
    }
}
post("this program is a process: " .: (full ? found : len(Sys.processes()) == 0))

bool netOk = true
for (dictionary<string, any> n in Sys.network()) {
    number received = n["received"]
    netOk = netOk and received >= 0
}
post("network speeds are not negative: " .: netOk)

bool gpuOk = true
for (dictionary<string, any> g in Sys.gpus()) {
    number usage = g["usage"]
    gpuOk = gpuOk and usage >= -1 and usage <= 100
}
post("gpu readings are in range: " .: gpuOk)
