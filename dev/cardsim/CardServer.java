// Dev-only OpenPGP card simulator: SmartPGP inside jCardSim, over TCP.
// Frame: 4-byte big-endian length N + N bytes of command APDU; reply: 4-byte length + response (data + SW).
// N = 0 resets the card (state kept, as on a real card) and the reply is the ATR.
// Logs INS and SW only, never command or response data (PINs, keys).

import com.licel.jcardsim.base.Simulator;
import com.licel.jcardsim.utils.AIDUtil;
import fr.anssi.smartpgp.SmartPGPApplet;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.EOFException;
import java.io.IOException;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.net.Socket;

public final class CardServer {
    static final String AID = "D276000124010304AFAF000000010000";
    static final int MAX_FRAME = 70000;

    public static void main(String[] args) throws Exception {
        int port = args.length > 0 ? Integer.parseInt(args[0]) : 35963;
        Simulator sim = new Simulator();
        // SmartPGP's install() reads the instance AID as [length, bytes...] from the install parameters.
        byte[] aid = hexBytes(AID);
        byte[] params = new byte[aid.length + 1];
        params[0] = (byte) aid.length;
        System.arraycopy(aid, 0, params, 1, aid.length);
        sim.installApplet(AIDUtil.create(AID), SmartPGPApplet.class, params, (short) 0, (byte) params.length);
        System.out.println("SmartPGP installed, AID " + AID + ", ATR " + hex(sim.getATR()));
        try (ServerSocket server = new ServerSocket(port, 1, InetAddress.getLoopbackAddress())) {
            System.out.println("listening on 127.0.0.1:" + port);
            while (true) {
                try (Socket s = server.accept()) {
                    System.out.println("connected " + s.getRemoteSocketAddress());
                    serve(sim, s);
                } catch (IOException e) {
                    System.out.println("connection ended: " + e.getClass().getSimpleName());
                }
            }
        }
    }

    static void serve(Simulator sim, Socket s) throws IOException {
        DataInputStream in = new DataInputStream(s.getInputStream());
        DataOutputStream out = new DataOutputStream(s.getOutputStream());
        while (true) {
            int n;
            try {
                n = in.readInt();
            } catch (EOFException e) {
                System.out.println("disconnected");
                return;
            }
            if (n < 0 || n > MAX_FRAME) throw new IOException("bad frame length");
            byte[] resp;
            if (n == 0) {
                sim.reset();
                resp = sim.getATR();
                System.out.println("RESET -> ATR " + hex(resp));
            } else {
                byte[] cmd = new byte[n];
                in.readFully(cmd);
                try {
                    resp = sim.transmitCommand(cmd);
                } catch (RuntimeException e) {
                    System.out.println("simulator error: " + e);
                    resp = new byte[] {(byte) 0x6F, 0x00};
                }
                int sw = resp.length >= 2 ? ((resp[resp.length - 2] & 0xff) << 8) | (resp[resp.length - 1] & 0xff) : 0;
                System.out.printf("CLA %02X INS %02X P1P2 %02X%02X Lc-frame %d -> SW %04X, %d data bytes%n",
                        cmd[0] & 0xff, n > 1 ? cmd[1] & 0xff : 0, n > 2 ? cmd[2] & 0xff : 0, n > 3 ? cmd[3] & 0xff : 0,
                        n, sw, Math.max(0, resp.length - 2));
            }
            out.writeInt(resp.length);
            out.write(resp);
            out.flush();
        }
    }

    static byte[] hexBytes(String s) {
        byte[] b = new byte[s.length() / 2];
        for (int i = 0; i < b.length; i++) b[i] = (byte) Integer.parseInt(s.substring(2 * i, 2 * i + 2), 16);
        return b;
    }

    static String hex(byte[] b) {
        StringBuilder sb = new StringBuilder();
        for (byte x : b) sb.append(String.format("%02X", x & 0xff));
        return sb.toString();
    }
}
