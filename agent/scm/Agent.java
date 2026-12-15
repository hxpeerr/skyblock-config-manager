package scm;

import java.io.BufferedReader;
import java.io.File;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.TimeUnit;

public final class Agent {
    private Agent() {
    }

    public static void premain(String args) {
        try {
            run();
        } catch (Throwable t) {
            System.out.println("Skyblock Config Manager: couldn't apply your picks: " + t);
        }
    }

    static void run() throws Exception {
        String state;
        String exe;
        InputStream in = Agent.class.getResourceAsStream("/scm-agent.txt");
        if (in == null) {
            return;
        }
        try (BufferedReader r = new BufferedReader(new InputStreamReader(in, StandardCharsets.UTF_8))) {
            state = r.readLine();
            exe = r.readLine();
        }
        if (!"on".equals(state) || exe == null || !new File(exe).isFile()) {
            return;
        }
        File config = new File(gameDir(System.getProperty("sun.java.command", ""), System.getProperty("user.dir", ".")), "config");
        if (!config.isDirectory()) {
            return;
        }
        Process p = new ProcessBuilder(exe, "--apply-at-launch", config.getAbsolutePath())
            .redirectErrorStream(true)
            .redirectOutput(ProcessBuilder.Redirect.INHERIT)
            .start();
        if (!p.waitFor(60, TimeUnit.SECONDS)) {
            p.destroy();
            System.out.println("Skyblock Config Manager: gave up after a minute, so the game starts without your picks.");
        }
    }

    static File gameDir(String command, String cwd) {
        int at = command.indexOf(" --gameDir ");
        if (at >= 0) {
            String rest = command.substring(at + 11);
            int end = rest.indexOf(" --");
            String dir = (end >= 0 ? rest.substring(0, end) : rest).trim();
            if (!dir.isEmpty()) {
                return new File(dir).isAbsolute() ? new File(dir) : new File(cwd, dir);
            }
        }
        return new File(cwd);
    }
}
