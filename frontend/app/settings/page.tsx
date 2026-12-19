import { SignOut } from "../../components/sign-out";
import { Appearance } from "./appearance";

export default function Settings() {
  return (
    <>
      <h1 className="text-2xl font-semibold">Settings</h1>
      <Appearance />
      <div className="mt-8">
        <SignOut />
      </div>
    </>
  );
}
